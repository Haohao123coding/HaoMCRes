use fastnbt::stream::{Parser, Value};
use std::{
    io::{self, Cursor},
    ops::Range,
};

// Find the tag or the insertion point at the end of its parent compound.
pub(crate) fn tag_range(bytes: &[u8], parents: &[&str], tag: &str) -> io::Result<Range<usize>> {
    let mut parser = Parser::new(Cursor::new(bytes));
    if !matches!(parser.next(), Ok(Value::Compound(_))) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "missing NBT root compound",
        ));
    }
    let (mut depth, mut matched) = (1, 0);
    loop {
        let start = parser.get_ref().position() as usize;
        match parser
            .next()
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?
        {
            Value::Compound(Some(name))
                if depth == matched + 1 && parents.get(matched) == Some(&name.as_str()) =>
            {
                matched += 1;
                depth += 1;
            }
            Value::Compound(_) | Value::List(..) => depth += 1,
            Value::CompoundEnd if depth == matched + 1 => {
                if matched == parents.len() {
                    return Ok(start..start);
                }
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "missing NBT compound",
                ));
            }
            Value::CompoundEnd | Value::ListEnd => depth -= 1,
            Value::String(Some(name), _)
            | Value::Byte(Some(name), _)
            | Value::Int(Some(name), _)
                if matched == parents.len() && depth == matched + 1 && name == tag =>
            {
                return Ok(start..parser.get_ref().position() as usize);
            }
            _ => {}
        }
    }
}
