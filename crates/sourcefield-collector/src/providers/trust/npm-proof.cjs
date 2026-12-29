// Use only the verifier installation prepared from the release lock.
// Verify the registry publication and the actual GitHub build separately.
"use strict";
const fs = require("node:fs");
const path = require("node:path");

function requireMatch(value) {
    if (!value) {
        throw new Error("untrusted evidence");
    }
}

function subject(attestations, predicate, expectedName, digest) {
    const matches = attestations.filter(a => a.predicateType === predicate);
    requireMatch(matches.length === 1);
    const {bundle} = matches[0];
    const envelope = bundle.dsseEnvelope;
    requireMatch(envelope.payloadType === "application/vnd.in-toto+json");
    requireMatch(envelope.signatures.length === 1);
    const statement = JSON.parse(Buffer.from(envelope.payload, "base64").toString("utf8"));
    requireMatch(statement.predicateType === predicate && statement.subject.length === 1);
    const [item] = statement.subject;
    requireMatch(item.name === expectedName && item.digest.sha512 === digest);

    return {bundle, statement};
}

async function verify() {
    const [file, root, name, version, integrity, repository, id, workflow] = process.argv.slice(1);
    const {attestations} = JSON.parse(fs.readFileSync(file, "utf8"));
    const purl = "pkg:npm/" + name.replace(/^@/, "%40") + "@" + version;
    const digest = Buffer.from(integrity.slice(7), "base64");
    requireMatch(digest.length === 64 && "sha512-" + digest.toString("base64") === integrity);
    const build = subject(attestations, "https://slsa.dev/provenance/v1", purl, digest.toString("hex"));
    const publish = subject(attestations, "https://github.com/npm/attestation/tree/main/specs/publish/v0.1",
        purl, digest.toString("hex"));
    const authorization = publish.statement.predicate;
    requireMatch(authorization.name === name && authorization.version === version);
    requireMatch(authorization.registry === "https://registry.npmjs.org");
    const source = "https://github.com/" + repository;
    const definition = build.statement.predicate.buildDefinition;
    const config = definition.externalParameters.workflow;
    requireMatch(config.repository === source && /^\.github\/workflows\/[A-Za-z0-9._-]+\.ya?ml$/.test(config.path));
    requireMatch(/^refs\/(heads|tags)\/[A-Za-z0-9._/-]+$/.test(config.ref));
    requireMatch(definition.resolvedDependencies.length === 1);
    const [dependency] = definition.resolvedDependencies;
    requireMatch(dependency.uri === "git+" + source + "@" + config.ref);
    const revision = dependency.digest.gitCommit;
    requireMatch(/^[a-f0-9]{40}$/.test(revision));
    const identity = source + "/" + workflow + "@" + config.ref;

    const modules = path.join(root, "node_modules");
    const lock = JSON.parse(fs.readFileSync(path.join(root, "package-lock.json"), "utf8"));
    for (const [moduleName, entry] of Object.entries(lock.packages)) {
        if (moduleName && !entry.optional) {
            requireMatch(require(path.join(root, moduleName, "package.json")).version === entry.version);
        }
    }

    const sigstore = require(path.join(modules, "sigstore"));
    const tuf = require(path.join(modules, "@sigstore", "tuf"));
    const tufCachePath = path.join(path.dirname(file), "trust");
    const client = await tuf.initTUF({cachePath: tufCachePath});
    const keys = JSON.parse(await client.getTarget("registry.npmjs.org/keys.json")).keys;
    const keyId = publish.bundle.dsseEnvelope.signatures[0].keyid;
    const registryKey = keys.find(key => key.keyId === keyId);
    requireMatch(registryKey && publish.bundle.verificationMaterial.publicKey);
    const time = Number(publish.bundle.verificationMaterial.tlogEntries[0].integratedTime) * 1000;
    const {validFor, rawBytes} = registryKey.publicKey;
    requireMatch(time >= Date.parse(validFor.start) && (!validFor.end || time < Date.parse(validFor.end)));
    const pem = "-----BEGIN PUBLIC KEY-----\n" + rawBytes + "\n-----END PUBLIC KEY-----";
    const publisher = await sigstore.verify(publish.bundle, {
        keySelector: () => pem, tufForceCache: true, tufCachePath,
    });
    requireMatch(!publisher.identity && publisher.key.equals(require("node:crypto").createPublicKey(pem)));
    // A reusable workflow may sign for a caller in the same repository.
    // Bind the signer to policy and the caller to its separate certificate claim.
    const caller = source + "/" + config.path + "@" + config.ref;
    const claims = [
        [9, identity], [10, revision], [12, source], [13, revision], [14, config.ref],
        [15, id], [18, caller], [19, revision], [22, "public"],
    ];
    const options = {
        certificateIssuer: "https://token.actions.githubusercontent.com",
        certificateIdentityURI: "^" + identity.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "$",
        certificateOIDs: Object.fromEntries(claims.map(([suffix, value]) => ["1.3.6.1.4.1.57264.1." + suffix, value])),
        tufForceCache: true,
        tufCachePath,
    };
    const signer = await sigstore.verify(build.bundle, options);
    requireMatch(signer.identity.subjectAlternativeName === identity);
    process.stdout.write(revision);
}

verify().catch(() => { process.exitCode = 1; });
