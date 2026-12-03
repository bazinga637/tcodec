use crate::generator::OpCode;
use crate::lexer::Span;
use crate::parser::CompoundOperator;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::rc::Rc;

const MAGIC: &[u8; 9] = b"TCODE_BIN";

pub fn serialize_bundle(
    bytecode: &[OpCode],
    funcs: &HashMap<String, usize>,
    line_table: &[(usize, Span)],
    files: &[String],
) -> Vec<u8> {
    let mut out = Vec::new();

    // 1. Write user_functions map
    out.extend_from_slice(&(funcs.len() as u32).to_le_bytes());
    for (name, addr) in funcs {
        write_str(&mut out, name);
        out.extend_from_slice(&(*addr as u64).to_le_bytes());
    }

    // In serialize_bundle (right after writing funcs, before line_table):
    out.extend_from_slice(&(files.len() as u32).to_le_bytes());
    for f in files {
        write_str(&mut out, f);
    }

    out.extend_from_slice(&(line_table.len() as u32).to_le_bytes());
    for (ip, span) in line_table {
        out.extend_from_slice(&(*ip as u64).to_le_bytes());
        out.extend_from_slice(&(span.file_id as u64).to_le_bytes());
        out.extend_from_slice(&(span.line as u64).to_le_bytes());
        out.extend_from_slice(&(span.column as u64).to_le_bytes());
    }

    // 3. Write bytecode instructions (remove OpCode::LineUpdate arm)
    out.extend_from_slice(&(bytecode.len() as u32).to_le_bytes());
    for op in bytecode {
        match op {
            OpCode::PushInt(n) => {
                out.push(0x01);
                out.extend_from_slice(&n.to_le_bytes());
            }
            OpCode::PushFloat(n) => {
                out.push(0x02);
                out.extend_from_slice(&n.to_le_bytes());
            }
            OpCode::PushString(s) => {
                out.push(0x03);
                write_str(&mut out, s);
            }
            OpCode::PushBoolean(b) => {
                out.push(0x04);
                out.push(u8::from(*b));
            }
            OpCode::PushNil => out.push(0x05),
            OpCode::GetLocal(slot) => {
                out.push(0x06);
                out.extend_from_slice(&(*slot as u64).to_le_bytes());
            }
            OpCode::SetLocal(slot) => {
                out.push(0x07);
                out.extend_from_slice(&(*slot as u64).to_le_bytes());
            }
            OpCode::GetIndex => out.push(0x08),
            OpCode::SetIndex => out.push(0x09),
            OpCode::GetLocalIndex(slot) => {
                out.push(0x0A);
                out.extend_from_slice(&(*slot as u64).to_le_bytes());
            }
            OpCode::SetLocalIndex(slot) => {
                out.push(0x0B);
                out.extend_from_slice(&(*slot as u64).to_le_bytes());
            }
            OpCode::CompoundAssignLocalIndex(slot, op) => {
                out.push(0x0C);
                out.extend_from_slice(&(*slot as u64).to_le_bytes());
                out.push(encode_compound(*op));
            }
            OpCode::Add => out.push(0x0D),
            OpCode::Sub => out.push(0x0E),
            OpCode::Mul => out.push(0x0F),
            OpCode::Div => out.push(0x10),
            OpCode::Mod => out.push(0x11),
            OpCode::CompoundAssignLocal(slot, op) => {
                out.push(0x12);
                out.extend_from_slice(&(*slot as u64).to_le_bytes());
                out.push(encode_compound(*op));
            }
            OpCode::CompoundAssignIndex(op) => {
                out.push(0x13);
                out.push(encode_compound(*op));
            }
            OpCode::Equal => out.push(0x14),
            OpCode::NotEqual => out.push(0x15),
            OpCode::LessThan => out.push(0x16),
            OpCode::GreaterThan => out.push(0x17),
            OpCode::LessEqual => out.push(0x18),
            OpCode::GreaterEqual => out.push(0x19),
            OpCode::And => out.push(0x1A),
            OpCode::Or => out.push(0x1B),
            OpCode::Negate => out.push(0x1C),
            OpCode::Not => out.push(0x1D),
            OpCode::Pop => out.push(0x1E),
            OpCode::Dup => out.push(0x2F),
            OpCode::BuildArray(count) => {
                out.push(0x1F);
                out.extend_from_slice(&(*count as u64).to_le_bytes());
            }
            OpCode::CallMethod { name, arg_count } => {
                out.push(0x20);
                write_str(&mut out, name);
                out.extend_from_slice(&(*arg_count as u64).to_le_bytes());
            }
            OpCode::CallFunction { name, arg_count } => {
                out.push(0x21);
                write_str(&mut out, name);
                out.extend_from_slice(&(*arg_count as u64).to_le_bytes());
            }
            OpCode::Jump(target) => {
                out.push(0x22);
                out.extend_from_slice(&(*target as u64).to_le_bytes());
            }
            OpCode::JumpIfFalse(target) => {
                out.push(0x23);
                out.extend_from_slice(&(*target as u64).to_le_bytes());
            }
            OpCode::Return => out.push(0x24),

            OpCode::CallUserFunction { address, arg_count } => {
                out.push(0x26);
                out.extend_from_slice(&(*address as u64).to_le_bytes());
                out.extend_from_slice(&(*arg_count as u64).to_le_bytes());
            }
            OpCode::SubLocalInt(slot, k) => {
                out.push(0x27);
                out.extend_from_slice(&(*slot as u64).to_le_bytes());
                out.extend_from_slice(&k.to_le_bytes());
            }
            OpCode::AddLocalInt(slot, k) => {
                out.push(0x28);
                out.extend_from_slice(&(*slot as u64).to_le_bytes());
                out.extend_from_slice(&k.to_le_bytes());
            }
            OpCode::JumpIfLocalGtInt(slot, k, target) => {
                out.push(0x29);
                out.extend_from_slice(&(*slot as u64).to_le_bytes());
                out.extend_from_slice(&k.to_le_bytes());
                out.extend_from_slice(&(*target as u64).to_le_bytes());
            }
            OpCode::BuildStruct(count) => {
                out.push(0x2A);
                out.extend_from_slice(&(*count as u64).to_le_bytes());
            }
            OpCode::GetField(slot) => {
                out.push(0x2B);
                out.extend_from_slice(&(*slot as u64).to_le_bytes());
            }
            OpCode::SetField(slot) => {
                out.push(0x2C);
                out.extend_from_slice(&(*slot as u64).to_le_bytes());
            }
            OpCode::BuildEnum { tag, arg_count } => {
                out.push(0x2D);
                out.extend_from_slice(&(*tag as u64).to_le_bytes());
                out.extend_from_slice(&(*arg_count as u64).to_le_bytes());
            }
            OpCode::MatchEnum { tag, jump_if_not } => {
                out.push(0x2E);
                out.extend_from_slice(&(*tag as u64).to_le_bytes());
                out.extend_from_slice(&(*jump_if_not as u64).to_le_bytes());
            }
        }
    }
    out
}

pub fn deserialize_bundle(
    data: &[u8],
) -> Result<
    (
        Vec<OpCode>,
        HashMap<String, usize>,
        Vec<(usize, Span)>,
        Vec<String>,
    ),
    String,
> {
    let mut cursor = 0;

    let func_count = read_u32(data, &mut cursor)? as usize;
    let mut funcs = HashMap::with_capacity(func_count);
    for _ in 0..func_count {
        let name = read_str(data, &mut cursor)?;
        let addr = read_u64(data, &mut cursor)? as usize;
        funcs.insert(name, addr);
    }

    let file_count = read_u32(data, &mut cursor)? as usize;
    let mut files = Vec::with_capacity(file_count);
    for _ in 0..file_count {
        files.push(read_str(data, &mut cursor)?);
    }

    let line_count = read_u32(data, &mut cursor)? as usize;
    let mut line_table = Vec::with_capacity(line_count);
    for _ in 0..line_count {
        let ip = read_u64(data, &mut cursor)? as usize;
        let file_id = read_u64(data, &mut cursor)? as usize;
        let line = read_u64(data, &mut cursor)? as usize;
        let column = read_u64(data, &mut cursor)? as usize;
        line_table.push((
            ip,
            Span {
                file_id,
                line,
                column,
            },
        ));
    }

    let op_count = read_u32(data, &mut cursor)? as usize;
    let mut bytecode = Vec::with_capacity(op_count);
    for _ in 0..op_count {
        let tag = read_u8(data, &mut cursor)?;
        let op = match tag {
            0x01 => OpCode::PushInt(read_i32(data, &mut cursor)?),
            0x02 => OpCode::PushFloat(read_f64(data, &mut cursor)?),
            0x03 => OpCode::PushString(Rc::new(read_str(data, &mut cursor)?)),
            0x04 => OpCode::PushBoolean(read_u8(data, &mut cursor)? != 0),
            0x05 => OpCode::PushNil,
            0x06 => OpCode::GetLocal(read_u64(data, &mut cursor)? as usize),
            0x07 => OpCode::SetLocal(read_u64(data, &mut cursor)? as usize),
            0x08 => OpCode::GetIndex,
            0x09 => OpCode::SetIndex,
            0x0A => OpCode::GetLocalIndex(read_u64(data, &mut cursor)? as usize),
            0x0B => OpCode::SetLocalIndex(read_u64(data, &mut cursor)? as usize),
            0x0C => {
                let slot = read_u64(data, &mut cursor)? as usize;
                let cop = decode_compound(read_u8(data, &mut cursor)?)?;
                OpCode::CompoundAssignLocalIndex(slot, cop)
            }
            0x0D => OpCode::Add,
            0x0E => OpCode::Sub,
            0x0F => OpCode::Mul,
            0x10 => OpCode::Div,
            0x11 => OpCode::Mod,
            0x12 => {
                let slot = read_u64(data, &mut cursor)? as usize;
                let cop = decode_compound(read_u8(data, &mut cursor)?)?;
                OpCode::CompoundAssignLocal(slot, cop)
            }
            0x13 => OpCode::CompoundAssignIndex(decode_compound(read_u8(data, &mut cursor)?)?),
            0x14 => OpCode::Equal,
            0x15 => OpCode::NotEqual,
            0x16 => OpCode::LessThan,
            0x17 => OpCode::GreaterThan,
            0x18 => OpCode::LessEqual,
            0x19 => OpCode::GreaterEqual,
            0x1A => OpCode::And,
            0x1B => OpCode::Or,
            0x1C => OpCode::Negate,
            0x1D => OpCode::Not,
            0x1E => OpCode::Pop,
            0x1F => OpCode::BuildArray(read_u64(data, &mut cursor)? as usize),
            0x20 => {
                let name = Rc::new(read_str(data, &mut cursor)?);
                let arg_count = read_u64(data, &mut cursor)? as usize;
                OpCode::CallMethod { name, arg_count }
            }
            0x21 => {
                let name = Rc::new(read_str(data, &mut cursor)?);
                let arg_count = read_u64(data, &mut cursor)? as usize;
                OpCode::CallFunction { name, arg_count }
            }
            0x22 => OpCode::Jump(read_u64(data, &mut cursor)? as usize),
            0x23 => OpCode::JumpIfFalse(read_u64(data, &mut cursor)? as usize),
            0x24 => OpCode::Return,
            0x26 => {
                let address = read_u64(data, &mut cursor)? as usize;
                let arg_count = read_u64(data, &mut cursor)? as usize;
                OpCode::CallUserFunction { address, arg_count }
            }
            0x27 => {
                let slot = read_u64(data, &mut cursor)? as usize;
                let k = read_i32(data, &mut cursor)?;
                OpCode::SubLocalInt(slot, k)
            }
            0x28 => {
                let slot = read_u64(data, &mut cursor)? as usize;
                let k = read_i32(data, &mut cursor)?;
                OpCode::AddLocalInt(slot, k)
            }
            0x29 => {
                let slot = read_u64(data, &mut cursor)? as usize;
                let k = read_i32(data, &mut cursor)?;
                let target = read_u64(data, &mut cursor)? as usize;
                OpCode::JumpIfLocalGtInt(slot, k, target)
            }
            0x2A => OpCode::BuildStruct(read_u64(data, &mut cursor)? as usize),
            0x2B => OpCode::GetField(read_u64(data, &mut cursor)? as usize),
            0x2C => OpCode::SetField(read_u64(data, &mut cursor)? as usize),
            0x2D => {
                let tag = read_u64(data, &mut cursor)? as usize;
                let arg_count = read_u64(data, &mut cursor)? as usize;
                OpCode::BuildEnum { tag, arg_count }
            }
            0x2E => {
                let tag = read_u64(data, &mut cursor)? as usize;
                let jump_if_not = read_u64(data, &mut cursor)? as usize;
                OpCode::MatchEnum { tag, jump_if_not }
            }
            0x2F => OpCode::Dup,
            _ => return Err(format!("Corrupt bytecode opcode tag: {:#x}", tag)),
        };
        bytecode.push(op);
    }

    Ok((bytecode, funcs, line_table, files))
}

/// Copies the current tcodec executable and appends the serialized bytecode payload
pub fn build_executable(
    output_path: &Path,
    bytecode: &[OpCode],
    funcs: &HashMap<String, usize>,
    line_table: &[(usize, Span)],
    files: &[String],
) -> Result<(), String> {
    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    fs::copy(&current_exe, output_path).map_err(|e| e.to_string())?;

    let payload = serialize_bundle(bytecode, funcs, line_table, files);
    let mut out_file = OpenOptions::new()
        .append(true)
        .open(output_path)
        .map_err(|e| e.to_string())?;

    out_file.write_all(&payload).map_err(|e| e.to_string())?;
    out_file
        .write_all(&(payload.len() as u64).to_le_bytes())
        .map_err(|e| e.to_string())?;
    out_file.write_all(MAGIC).map_err(|e| e.to_string())?;
    out_file.flush().map_err(|e| e.to_string())?;

    Ok(())
}

/// Checks if the running binary has bundled bytecode attached at its tail
pub fn load_embedded_bundle() -> Option<
    Result<
        (
            Vec<OpCode>,
            HashMap<String, usize>,
            Vec<(usize, Span)>,
            Vec<String>,
        ),
        String,
    >,
> {
    let exe_path = std::env::current_exe().ok()?;
    let mut file = File::open(exe_path).ok()?;
    let file_len = file.metadata().ok()?.len();

    // Footer is 8 bytes (u64 payload length) + 9 bytes (MAGIC) = 17 bytes
    if file_len < 17 {
        return None;
    }

    file.seek(SeekFrom::End(-17)).ok()?;
    let mut footer = [0u8; 17];
    file.read_exact(&mut footer).ok()?;

    if &footer[8..17] != MAGIC {
        return None;
    }

    let payload_len = u64::from_le_bytes(footer[0..8].try_into().ok()?);
    if file_len < 17 + payload_len {
        return Some(Err("Corrupted executable bundle footer.".to_string()));
    }

    file.seek(SeekFrom::End(-(17 + payload_len as i64))).ok()?;
    let mut payload = vec![0u8; payload_len as usize];
    file.read_exact(&mut payload).ok()?;
    Some(deserialize_bundle(&payload))
}
// --- Binary helpers ---
fn encode_compound(op: CompoundOperator) -> u8 {
    match op {
        CompoundOperator::Add => 1,
        CompoundOperator::Sub => 2,
        CompoundOperator::Mul => 3,
        CompoundOperator::Div => 4,
        CompoundOperator::Mod => 5,
    }
}
fn decode_compound(b: u8) -> Result<CompoundOperator, String> {
    match b {
        1 => Ok(CompoundOperator::Add),
        2 => Ok(CompoundOperator::Sub),
        3 => Ok(CompoundOperator::Mul),
        4 => Ok(CompoundOperator::Div),
        5 => Ok(CompoundOperator::Mod),
        _ => Err("Invalid compound operator byte".to_string()),
    }
}
fn write_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}
fn read_u8(data: &[u8], cursor: &mut usize) -> Result<u8, String> {
    let b = *data.get(*cursor).ok_or("Unexpected EOF")?;
    *cursor += 1;
    Ok(b)
}
fn read_u32(data: &[u8], cursor: &mut usize) -> Result<u32, String> {
    let bytes: [u8; 4] = data
        .get(*cursor..*cursor + 4)
        .ok_or("Unexpected EOF")?
        .try_into()
        .unwrap();
    *cursor += 4;
    Ok(u32::from_le_bytes(bytes))
}
fn read_i32(data: &[u8], cursor: &mut usize) -> Result<i32, String> {
    let bytes: [u8; 4] = data
        .get(*cursor..*cursor + 4)
        .ok_or("Unexpected EOF")?
        .try_into()
        .unwrap();
    *cursor += 4;
    Ok(i32::from_le_bytes(bytes))
}
fn read_u64(data: &[u8], cursor: &mut usize) -> Result<u64, String> {
    let bytes: [u8; 8] = data
        .get(*cursor..*cursor + 8)
        .ok_or("Unexpected EOF")?
        .try_into()
        .unwrap();
    *cursor += 8;
    Ok(u64::from_le_bytes(bytes))
}
fn read_f64(data: &[u8], cursor: &mut usize) -> Result<f64, String> {
    let bytes: [u8; 8] = data
        .get(*cursor..*cursor + 8)
        .ok_or("Unexpected EOF")?
        .try_into()
        .unwrap();
    *cursor += 8;
    Ok(f64::from_le_bytes(bytes))
}
fn read_str(data: &[u8], cursor: &mut usize) -> Result<String, String> {
    let len = read_u32(data, cursor)? as usize;
    let slice = data.get(*cursor..*cursor + len).ok_or("Unexpected EOF")?;
    *cursor += len;
    String::from_utf8(slice.to_vec()).map_err(|e| e.to_string())
}
