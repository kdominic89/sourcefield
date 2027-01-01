//! Path data with absolute commands. Repeated coordinates continue the previous command.

use super::*;

/// Read the path of one shape, or name the first part that is not supported.
pub(super) fn read(data: &str) -> Result<Vec<IconPathCommand>, ValidationError> {
    let mut rest = Numbers { data };
    let mut commands = Vec::new();
    let mut repeated = None;

    loop {
        rest.skip_space();
        let Some(first) = rest.data.bytes().next() else {
            break;
        };

        let letter = if first.is_ascii_alphabetic() {
            rest.data = &rest.data[1..];
            first
        } else {
            rest.skip_comma();
            repeated.ok_or_else(|| invalid("path requires a command before these numbers"))?
        };

        commands.push(match letter {
            b'M' => IconPathCommand::Move { to: rest.point()? },
            b'L' => IconPathCommand::Line { to: rest.point()? },
            b'H' => IconPathCommand::Horizontal { x: rest.number()? },
            b'V' => IconPathCommand::Vertical { y: rest.number()? },
            b'Q' => IconPathCommand::Quadratic {
                control: rest.point()?,
                to: rest.point()?,
            },
            b'C' => IconPathCommand::Cubic {
                control1: rest.point()?,
                control2: rest.point()?,
                to: rest.point()?,
            },
            b'A' => IconPathCommand::Arc {
                radii: rest.point()?,
                rotation: rest.next_number()?,
                large_arc: rest.flag()?,
                sweep: rest.flag()?,
                to: rest.point()?,
            },
            b'Z' | b'z' => IconPathCommand::Close {},
            _ => {
                return Err(invalid(
                    "path supports only the absolute commands M L H V Q C A Z",
                ));
            }
        });

        // More coordinates after a move draw lines. Nothing can follow a close.
        repeated = match letter {
            b'M' => Some(b'L'),
            b'Z' | b'z' => None,
            other => Some(other),
        };

        if commands.len() > MAX_ICON_PATH_COMMANDS {
            return Err(invalid("path exceeds 256 commands"));
        }
    }

    Ok(commands)
}

/// The unread rest of the path data.
struct Numbers<'a> {
    data: &'a str,
}

impl Numbers<'_> {
    fn skip_space(&mut self) {
        self.data = self
            .data
            .trim_start_matches([' ', '\t', '\r', '\n', '\u{c}']);
    }

    /// Skip at most one comma with the space around it.
    fn skip_comma(&mut self) {
        self.skip_space();

        if let Some(rest) = self.data.strip_prefix(',') {
            self.data = rest;
            self.skip_space();
        }
    }

    /// Numbers may touch when a sign or a second decimal point separates them.
    fn number(&mut self) -> Result<f32, ValidationError> {
        self.skip_space();
        let bytes = self.data.as_bytes();
        let digits = |from: usize| {
            bytes[from..]
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count()
        };
        let mut end = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
        end += digits(end);

        if bytes.get(end) == Some(&b'.') {
            end += 1 + digits(end + 1);
        }

        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
            let exponent = digits(end + 1 + sign);

            if exponent > 0 {
                end += 1 + sign + exponent;
            }
        }

        let number = self.data[..end]
            .parse::<f32>()
            .ok()
            .filter(|number| number.is_finite())
            .ok_or_else(|| invalid("path command has missing or malformed numbers"))?;
        self.data = &self.data[end..];

        Ok(number)
    }

    fn point(&mut self) -> Result<[f32; 2], ValidationError> {
        let x = self.next_number()?;
        let y = self.next_number()?;

        Ok([x, y])
    }

    /// Read a number that may follow another one of the same command.
    fn next_number(&mut self) -> Result<f32, ValidationError> {
        self.skip_comma();
        self.number()
    }

    /// Arc flags are single digits that may touch the next value.
    fn flag(&mut self) -> Result<bool, ValidationError> {
        self.skip_comma();
        let flag = match self.data.bytes().next() {
            Some(b'0') => false,
            Some(b'1') => true,
            _ => return Err(invalid("path arc requires 0 or 1 as its flags")),
        };
        self.data = &self.data[1..];

        Ok(flag)
    }
}
