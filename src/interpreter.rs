use crate::generator::OpCode;
use crate::lexer::Span;
use crate::nativefns::NativeFn;
use crate::parser::CompoundOperator;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub struct Interpreter {
    bytecode: Vec<OpCode>,
    pub ip: usize,
    stack: Vec<RuntimeValue>,
    frames: Vec<CallFrame>,
    current_base: usize,
    natives: HashMap<String, NativeFn>,
    native_methods: HashMap<String, crate::nativemthds::NativeMethodFn>,
    pub user_functions: HashMap<String, usize>,
    line_table: Vec<(usize, Span)>,
}

#[derive(Debug, Clone, Copy)]
struct CallFrame {
    return_address: usize,
    base: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RuntimeValue {
    Int(i32),
    Float(f64),
    String(Rc<String>),
    Boolean(bool),
    Array(Rc<RefCell<Vec<RuntimeValue>>>),
    Struct(Rc<RefCell<Vec<RuntimeValue>>>),
    Enum {
        tag: usize,
        payload: Vec<RuntimeValue>,
    },
    Nil,
    Error(Box<String>),
}

// turns any list of printable arguments into a RuntimeValue::Error()
macro_rules! error {
    ($first:expr $(, $extra:expr)* $(,)?) => {{
        let err = $first.to_string();
        $(
            let err = format!("{}{}", err, $extra);
        )*
        Err(err)
        }};
}

impl Interpreter {
    pub fn new(
        bytecode: Vec<OpCode>,
        natives: HashMap<String, NativeFn>,
        native_methods: HashMap<String, crate::nativemthds::NativeMethodFn>,
        user_functions: HashMap<String, usize>,
        line_table: Vec<(usize, Span)>,
    ) -> Self {
        // Pre-allocate 256 global local slots right at the bottom of `stack`
        let mut stack = Vec::with_capacity(4096);
        stack.resize(256, RuntimeValue::Nil);

        let mut frames = Vec::with_capacity(256);
        frames.push(CallFrame {
            return_address: 0,
            base: 0,
        });

        Self {
            bytecode,
            ip: 0,
            stack,
            frames,
            current_base: 0,
            natives,
            native_methods,
            user_functions,
            line_table,
        }
    }

    pub fn lookup_span(&self) -> Span {
        let failing_ip = self.ip.saturating_sub(1);
        match self
            .line_table
            .binary_search_by_key(&failing_ip, |&(ip, _)| ip)
        {
            Ok(idx) => self.line_table[idx].1,
            Err(0) => Span {
                file_id: 0,
                line: 1,
                column: 1,
            },
            Err(idx) => self.line_table[idx - 1].1,
        }
    }

    pub fn run(&mut self) -> Result<(), String> {
        trait ToF64 {
            fn to_f64(&self) -> Option<f64>;
        }
        impl ToF64 for RuntimeValue {
            fn to_f64(&self) -> Option<f64> {
                match self {
                    RuntimeValue::Int(n) => Some(*n as f64),
                    RuntimeValue::Float(n) => Some(*n),
                    _ => None,
                }
            }
        }

        while self.ip < self.bytecode.len() {
            let ip = self.ip;
            self.ip += 1;

            match &self.bytecode[ip] {
                OpCode::PushInt(n) => self.stack.push(RuntimeValue::Int(*n)),
                OpCode::PushFloat(n) => self.stack.push(RuntimeValue::Float(*n)),
                OpCode::PushString(s) => self.stack.push(RuntimeValue::String(Rc::clone(s))),
                OpCode::PushBoolean(b) => self.stack.push(RuntimeValue::Boolean(*b)),
                OpCode::PushNil => self.stack.push(RuntimeValue::Nil),

                OpCode::GetLocal(slot) => {
                    let val = self.stack[self.current_base + *slot].clone();
                    self.stack.push(val);
                }

                OpCode::SetLocal(slot) => {
                    let val = self.stack.pop().unwrap();
                    let idx = self.current_base + *slot;
                    if idx >= self.stack.len() {
                        self.stack.resize(idx + 1, RuntimeValue::Nil);
                    }
                    self.stack[idx] = val;
                }

                OpCode::GetIndex => {
                    let index_val = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Missing index operand")?;
                    let target = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Missing target operand")?;

                    let RuntimeValue::Int(idx_int) = index_val else {
                        return error!("Runtime Error: Index must be an <int>.");
                    };

                    if idx_int < 0 {
                        return error!(
                            "Runtime Error: Negative index ",
                            idx_int, " is out of bounds."
                        );
                    }
                    let idx = idx_int as usize;

                    match target {
                        RuntimeValue::Array(list_ptr) => {
                            let list = list_ptr.borrow();
                            if idx >= list.len() {
                                return error!(
                                    "Runtime Error: <array> index ",
                                    idx,
                                    " is out of bounds for length ",
                                    list.len()
                                );
                            }
                            self.stack.push(list[idx].clone());
                        }
                        RuntimeValue::String(s) => {
                            if let Some(ch) = s.chars().nth(idx) {
                                self.stack
                                    .push(RuntimeValue::String(Rc::new(ch.to_string())));
                            } else {
                                return error!(
                                    "Runtime Error: <string> index ",
                                    idx,
                                    " is out of bounds for length ",
                                    s.chars().count()
                                );
                            }
                        }
                        _ => return error!("Runtime Error: Cannot index into this type."),
                    }
                }

                OpCode::GetLocalIndex(slot) => {
                    let index_val = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Missing index operand")?;
                    let RuntimeValue::Int(idx_int) = index_val else {
                        return error!("Runtime Error: Index must be an <int>.");
                    };
                    if idx_int < 0 {
                        return error!(
                            "Runtime Error: Negative index ",
                            idx_int, " is out of bounds."
                        );
                    }
                    let idx = idx_int as usize;

                    let val = match &self.stack[self.current_base + *slot] {
                        RuntimeValue::Array(list_ptr) => {
                            let list = list_ptr.borrow();
                            if idx >= list.len() {
                                return error!(
                                    "Runtime Error: <array> index ",
                                    idx,
                                    " is out of bounds for length ",
                                    list.len()
                                );
                            }
                            list[idx].clone()
                        }
                        RuntimeValue::String(s) => {
                            if let Some(ch) = s.chars().nth(idx) {
                                RuntimeValue::String(Rc::new(ch.to_string()))
                            } else {
                                return error!(
                                    "Runtime Error: <string> index ",
                                    idx,
                                    " is out of bounds for length ",
                                    s.chars().count()
                                );
                            }
                        }
                        _ => return error!("Runtime Error: Cannot index into this type."),
                    };

                    self.stack.push(val);
                }

                OpCode::SetIndex => {
                    let value = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Missing value for index assignment")?;
                    let index_val = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Missing index for index assignment")?;
                    let target = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Missing target for index assignment")?;

                    let RuntimeValue::Int(idx_int) = index_val else {
                        return error!("Runtime Error: Array index must be an <int>.");
                    };

                    if idx_int < 0 {
                        return error!(
                            "Runtime Error: Negative index ",
                            idx_int, " is out of bounds."
                        );
                    }
                    let idx = idx_int as usize;

                    match target {
                        RuntimeValue::Array(list_ptr) => {
                            let mut list = list_ptr.borrow_mut();
                            if idx >= list.len() {
                                return error!(
                                    "Runtime Error: <array> index ",
                                    idx,
                                    " is out of bounds for length ",
                                    list.len()
                                );
                            }
                            list[idx] = value;
                        }
                        _ => {
                            return error!(
                            "Runtime Error: Index assignment is only supported on <array> types."
                        )
                        }
                    }
                }

                OpCode::SetLocalIndex(slot) => {
                    let value = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Missing value for index assignment")?;
                    let index_val = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Missing index for index assignment")?;

                    let RuntimeValue::Int(idx_int) = index_val else {
                        return error!("Runtime Error: Array index must be an <int>.");
                    };
                    if idx_int < 0 {
                        return error!(
                            "Runtime Error: Negative index ",
                            idx_int, " is out of bounds."
                        );
                    }
                    let idx = idx_int as usize;

                    match &self.stack[self.current_base + *slot] {
                        RuntimeValue::Array(list_ptr) => {
                            let mut list = list_ptr.borrow_mut();
                            if idx >= list.len() {
                                return error!(
                                    "Runtime Error: <array> index ",
                                    idx,
                                    " is out of bounds for length ",
                                    list.len()
                                );
                            }
                            list[idx] = value;
                        }
                        _ => {
                            return error!(
                            "Runtime Error: Index assignment is only supported on <array> types."
                        )
                        }
                    }
                }

                OpCode::CompoundAssignLocalIndex(slot, op) => {
                    let rhs = self.stack.pop().ok_or("Interpreter Error: Missing value")?;
                    let index_val = self.stack.pop().ok_or("Interpreter Error: Missing index")?;

                    let RuntimeValue::Int(idx_int) = index_val else {
                        return error!("Runtime Error: Array index must be an <int>.");
                    };
                    if idx_int < 0 {
                        return error!(
                            "Runtime Error: Negative index ",
                            idx_int, " is out of bounds."
                        );
                    }
                    let idx = idx_int as usize;

                    let RuntimeValue::Array(list_ptr) = &self.stack[self.current_base + *slot]
                    else {
                        return error!("Runtime Error: Compound index assignment is only supported on <array> types.");
                    };
                    let mut list = list_ptr.borrow_mut();
                    if idx >= list.len() {
                        return error!(
                            "Runtime Error: <array> index ",
                            idx,
                            " is out of bounds for length ",
                            list.len()
                        );
                    }

                    match (op, &mut list[idx], rhs) {
                        (
                            CompoundOperator::Add,
                            RuntimeValue::String(a),
                            RuntimeValue::String(b),
                        ) => {
                            Rc::make_mut(a).push_str(&b);
                        }
                        (CompoundOperator::Add, RuntimeValue::Int(a), RuntimeValue::Int(b)) => {
                            *a += b
                        }
                        (CompoundOperator::Sub, RuntimeValue::Int(a), RuntimeValue::Int(b)) => {
                            *a -= b
                        }
                        (CompoundOperator::Mul, RuntimeValue::Int(a), RuntimeValue::Int(b)) => {
                            *a *= b
                        }
                        (CompoundOperator::Div, RuntimeValue::Int(a), RuntimeValue::Int(b)) => {
                            if b == 0 {
                                return error!("Runtime Error: Division by zero.");
                            }
                            *a /= b;
                        }
                        (CompoundOperator::Mod, RuntimeValue::Int(a), RuntimeValue::Int(b)) => {
                            if b == 0 {
                                return error!("Runtime Error: Division by zero.");
                            }
                            *a %= b
                        }
                        (op, elem, rhs_val) => {
                            if let (Some(a), Some(b)) = (elem.to_f64(), rhs_val.to_f64()) {
                                let res = match op {
                                    CompoundOperator::Add => a + b,
                                    CompoundOperator::Sub => a - b,
                                    CompoundOperator::Mul => a * b,
                                    CompoundOperator::Div => {
                                        if b == 0.0 {
                                            return error!("Runtime Error: Division by zero.");
                                        }
                                        a / b
                                    }
                                    CompoundOperator::Mod => {
                                        if b == 0.0 {
                                            return error!("Runtime Error: Division by zero.");
                                        }
                                        a % b
                                    }
                                };
                                *elem = RuntimeValue::Float(res);
                            } else {
                                return error!("Runtime Error: Invalid operand types for compound index assignment.");
                            }
                        }
                    }
                }

                OpCode::Pop => {
                    self.stack
                        .pop()
                        .ok_or("Interpreter Error: Pop stack underflow")?;
                }

                OpCode::Dup => {
                    let top = self
                        .stack
                        .last()
                        .ok_or("Interpreter Error: Dup stack underflow")?
                        .clone();
                    self.stack.push(top);
                }

                OpCode::Not => {
                    let val = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Not operand missing")?;
                    if let RuntimeValue::Boolean(b) = val {
                        self.stack.push(RuntimeValue::Boolean(!b));
                    } else {
                        return error!(
                            "Runtime Error: Logical NOT (!) can only be applied to boolean type values.",
                        );
                    }
                }

                OpCode::Negate => {
                    let val = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Negate operand missing")?;
                    match val {
                        RuntimeValue::Int(n) => self.stack.push(RuntimeValue::Int(-n)),
                        RuntimeValue::Float(n) => self.stack.push(RuntimeValue::Float(-n)),
                        _ => {
                            return error!(
                            "Runtime Error: Negation (-) can only be applied to numeric values."
                        )
                        }
                    }
                }

                OpCode::Add => {
                    let r = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Add right operand missing")?;
                    let l = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Add left operand missing")?;
                    match (l, r) {
                        (RuntimeValue::Int(a), RuntimeValue::Int(b)) => {
                            self.stack.push(RuntimeValue::Int(a + b))
                        }
                        (RuntimeValue::Float(a), RuntimeValue::Float(b)) => {
                            self.stack.push(RuntimeValue::Float(a + b))
                        }
                        (RuntimeValue::Int(a), RuntimeValue::Float(b)) => {
                            self.stack.push(RuntimeValue::Float(a as f64 + b))
                        }
                        (RuntimeValue::Float(a), RuntimeValue::Int(b)) => {
                            self.stack.push(RuntimeValue::Float(a + b as f64))
                        }
                        (RuntimeValue::String(a), RuntimeValue::String(b)) => {
                            let mut owned = match Rc::try_unwrap(a) {
                                Ok(s) => s,
                                Err(shared) => {
                                    let mut s = String::with_capacity(shared.len() + b.len() + 32);
                                    s.push_str(&shared);
                                    s
                                }
                            };
                            owned.push_str(&b);
                            self.stack.push(RuntimeValue::String(Rc::new(owned)));
                        }

                        _ => {
                            return error!(
                                "Runtime Error: Invalid operand profiles for binary addition (+)."
                            )
                        }
                    }
                }

                OpCode::Sub => {
                    let r = self.stack.pop().unwrap();
                    let l = self.stack.pop().unwrap();
                    match (l, r) {
                        (RuntimeValue::Int(a), RuntimeValue::Int(b)) => {
                            self.stack.push(RuntimeValue::Int(a - b))
                        }
                        (RuntimeValue::Float(a), RuntimeValue::Float(b)) => {
                            self.stack.push(RuntimeValue::Float(a - b))
                        }
                        (RuntimeValue::Int(a), RuntimeValue::Float(b)) => {
                            self.stack.push(RuntimeValue::Float(a as f64 - b))
                        }
                        (RuntimeValue::Float(a), RuntimeValue::Int(b)) => {
                            self.stack.push(RuntimeValue::Float(a - b as f64))
                        }
                        _ => {
                            return error!(
                            "Runtime Error: Invalid operand profiles for binary subtraction (-)."
                        )
                        }
                    }
                }

                OpCode::Mul => {
                    let r = self.stack.pop().unwrap();
                    let l = self.stack.pop().unwrap();
                    match (l, r) {
                        (RuntimeValue::Int(a), RuntimeValue::Int(b)) => self.stack.push(RuntimeValue::Int(a * b)),
                        (RuntimeValue::Float(a), RuntimeValue::Float(b)) => self.stack.push(RuntimeValue::Float(a * b)),
                        (RuntimeValue::Int(a), RuntimeValue::Float(b)) => self.stack.push(RuntimeValue::Float(a as f64 * b)),
                        (RuntimeValue::Float(a), RuntimeValue::Int(b)) => self.stack.push(RuntimeValue::Float(a * b as f64)),
                        _ => return error!("Runtime Error: Invalid operand profiles for binary multiplication (*)."),
                    }
                }

                OpCode::Div => {
                    let r = self.stack.pop().unwrap();
                    let l = self.stack.pop().unwrap();
                    if let (Some(a), Some(b)) = (l.to_f64(), r.to_f64()) {
                        if b == 0.0 {
                            return error!("Runtime Error: Division by zero.");
                        }
                        if let (RuntimeValue::Int(ai), RuntimeValue::Int(bi)) = (&l, &r) {
                            if *bi == 0 {
                                return error!("Runtime Error: Division by zero.");
                            }
                            self.stack.push(RuntimeValue::Int(ai / bi));
                        } else {
                            self.stack.push(RuntimeValue::Float(a / b));
                        }
                    } else {
                        return error!(
                            "Runtime Error: Invalid operand profiles for binary division (/)."
                        );
                    }
                }

                OpCode::Mod => {
                    let r = self.stack.pop().unwrap();
                    let l = self.stack.pop().unwrap();
                    if let (RuntimeValue::Int(ai), RuntimeValue::Int(bi)) = (&l, &r) {
                        if *bi == 0 {
                            return error!("Runtime Error: Division by zero.");
                        }
                        self.stack.push(RuntimeValue::Int(ai % bi));
                    } else if let (Some(a), Some(b)) = (l.to_f64(), r.to_f64()) {
                        if b == 0.0 {
                            return error!("Runtime Error: Division by zero.");
                        }
                        self.stack.push(RuntimeValue::Float(a % b));
                    } else {
                        return error!(
                            "Runtime Error: Invalid operand profiles for binary modulo (%)."
                        );
                    }
                }

                OpCode::CompoundAssignLocal(slot, op) => {
                    let rhs = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: CompoundAssign stack underflow")?;

                    let lhs = &mut self.stack[self.current_base + *slot];

                    match (op, lhs, rhs) {
                        (
                            crate::parser::CompoundOperator::Add,
                            RuntimeValue::String(a),
                            RuntimeValue::String(b),
                        ) => {
                            Rc::make_mut(a).push_str(&b);
                        }
                        (
                            crate::parser::CompoundOperator::Add,
                            RuntimeValue::Int(a),
                            RuntimeValue::Int(b),
                        ) => *a += b,
                        (
                            crate::parser::CompoundOperator::Sub,
                            RuntimeValue::Int(a),
                            RuntimeValue::Int(b),
                        ) => *a -= b,
                        (
                            crate::parser::CompoundOperator::Mul,
                            RuntimeValue::Int(a),
                            RuntimeValue::Int(b),
                        ) => *a *= b,
                        (
                            crate::parser::CompoundOperator::Div,
                            RuntimeValue::Int(a),
                            RuntimeValue::Int(b),
                        ) => {
                            if b == 0 {
                                return error!("Runtime Error: Division by zero.");
                            }
                            *a /= b;
                        }
                        (
                            crate::parser::CompoundOperator::Mod,
                            RuntimeValue::Int(a),
                            RuntimeValue::Int(b),
                        ) => {
                            if b == 0 {
                                return error!("Runtime Error: Division by zero.");
                            }
                            *a %= b
                        }
                        (op, target, rhs_val) => {
                            if let (Some(a), Some(b)) = (target.to_f64(), rhs_val.to_f64()) {
                                let res = match op {
                                    crate::parser::CompoundOperator::Add => a + b,
                                    crate::parser::CompoundOperator::Sub => a - b,
                                    crate::parser::CompoundOperator::Mul => a * b,
                                    crate::parser::CompoundOperator::Div => {
                                        if b == 0.0 {
                                            return error!("Runtime Error: Division by zero.");
                                        }
                                        a / b
                                    }
                                    CompoundOperator::Mod => {
                                        if b == 0.0 {
                                            return error!("Runtime Error: Division by zero.");
                                        }
                                        a % b
                                    }
                                };
                                *target = RuntimeValue::Float(res);
                            } else {
                                return error!(
                                    "Runtime Error: Invalid operand types for compound assignment."
                                );
                            }
                        }
                    }
                }

                OpCode::CompoundAssignIndex(op) => {
                    let rhs = self.stack.pop().ok_or("Interpreter Error: Missing value")?;
                    let index_val = self.stack.pop().ok_or("Interpreter Error: Missing index")?;
                    let target = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Missing target")?;

                    let RuntimeValue::Int(idx_int) = index_val else {
                        return error!("Runtime Error: Array index must be an <int>.");
                    };
                    if idx_int < 0 {
                        return error!(
                            "Runtime Error: Negative index ",
                            idx_int, " is out of bounds."
                        );
                    }
                    let idx = idx_int as usize;

                    let RuntimeValue::Array(list_ptr) = target else {
                        return error!("Runtime Error: Compound index assignment is only supported on <array> types.");
                    };
                    let mut list = list_ptr.borrow_mut();
                    if idx >= list.len() {
                        return error!(
                            "Runtime Error: <array> index ",
                            idx,
                            " is out of bounds for length ",
                            list.len()
                        );
                    }

                    match (op, &mut list[idx], rhs) {
                        (
                            CompoundOperator::Add,
                            RuntimeValue::String(a),
                            RuntimeValue::String(b),
                        ) => {
                            Rc::make_mut(a).push_str(&b);
                        }
                        (CompoundOperator::Add, RuntimeValue::Int(a), RuntimeValue::Int(b)) => {
                            *a += b
                        }
                        (CompoundOperator::Sub, RuntimeValue::Int(a), RuntimeValue::Int(b)) => {
                            *a -= b
                        }
                        (CompoundOperator::Mul, RuntimeValue::Int(a), RuntimeValue::Int(b)) => {
                            *a *= b
                        }
                        (CompoundOperator::Div, RuntimeValue::Int(a), RuntimeValue::Int(b)) => {
                            if b == 0 {
                                return error!("Runtime Error: Division by zero.");
                            }
                            *a /= b;
                        }
                        (CompoundOperator::Mod, RuntimeValue::Int(a), RuntimeValue::Int(b)) => {
                            if b == 0 {
                                return error!("Runtime Error: Division by zero.");
                            }
                            *a %= b
                        }
                        (op, elem, rhs_val) => {
                            if let (Some(a), Some(b)) = (elem.to_f64(), rhs_val.to_f64()) {
                                let res = match op {
                                    CompoundOperator::Add => a + b,
                                    CompoundOperator::Sub => a - b,
                                    CompoundOperator::Mul => a * b,
                                    CompoundOperator::Div => {
                                        if b == 0.0 {
                                            return error!("Runtime Error: Division by zero.");
                                        }
                                        a / b
                                    }
                                    CompoundOperator::Mod => {
                                        if b == 0.0 {
                                            return error!("Runtime Error: Division by zero.");
                                        }
                                        a % b
                                    }
                                };
                                *elem = RuntimeValue::Float(res);
                            } else {
                                return error!("Runtime Error: Invalid operand types for compound index assignment.");
                            }
                        }
                    }
                }

                OpCode::LessThan => {
                    let r = self.stack.pop().unwrap();
                    let l = self.stack.pop().unwrap();
                    if let (Some(a), Some(b)) = (l.to_f64(), r.to_f64()) {
                        self.stack.push(RuntimeValue::Boolean(a < b));
                    } else {
                        return error!("Runtime Error: Comparisons demand numeric arguments.");
                    }
                }

                OpCode::GreaterThan => {
                    let r = self.stack.pop().unwrap();
                    let l = self.stack.pop().unwrap();
                    if let (Some(a), Some(b)) = (l.to_f64(), r.to_f64()) {
                        self.stack.push(RuntimeValue::Boolean(a > b));
                    } else {
                        return error!("Runtime Error: Comparisons demand numeric arguments.");
                    }
                }

                OpCode::LessEqual => {
                    let r = self.stack.pop().unwrap();
                    let l = self.stack.pop().unwrap();
                    if let (Some(a), Some(b)) = (l.to_f64(), r.to_f64()) {
                        self.stack.push(RuntimeValue::Boolean(a <= b));
                    } else {
                        return error!("Runtime Error: Comparisons demand numeric arguments.");
                    }
                }

                OpCode::GreaterEqual => {
                    let r = self.stack.pop().unwrap();
                    let l = self.stack.pop().unwrap();
                    if let (Some(a), Some(b)) = (l.to_f64(), r.to_f64()) {
                        self.stack.push(RuntimeValue::Boolean(a >= b));
                    } else {
                        return error!("Runtime Error: Comparisons demand numeric arguments.");
                    }
                }

                OpCode::Equal => {
                    let r = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Equal right operand missing")?;
                    let l = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Equal left operand missing")?;
                    let is_eq = match (&l, &r) {
                        (RuntimeValue::Int(a), RuntimeValue::Float(b)) => (*a as f64) == *b,
                        (RuntimeValue::Float(a), RuntimeValue::Int(b)) => *a == (*b as f64),
                        _ => l == r,
                    };
                    self.stack.push(RuntimeValue::Boolean(is_eq));
                }

                OpCode::NotEqual => {
                    let r = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: NotEqual right operand missing")?;
                    let l = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: NotEqual left operand missing")?;
                    let is_eq = match (&l, &r) {
                        (RuntimeValue::Int(a), RuntimeValue::Float(b)) => (*a as f64) == *b,
                        (RuntimeValue::Float(a), RuntimeValue::Int(b)) => *a == (*b as f64),
                        _ => l == r,
                    };
                    self.stack.push(RuntimeValue::Boolean(!is_eq));
                }

                OpCode::And => {
                    let r = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: And right operand missing")?;
                    let l = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: And left operand missing")?;

                    if let (RuntimeValue::Boolean(a), RuntimeValue::Boolean(b)) = (l, r) {
                        self.stack.push(RuntimeValue::Boolean(a && b));
                    } else {
                        return error!(
                            "Runtime Error: AND (&&) can only be applied to boolean values.",
                        );
                    }
                }

                OpCode::Or => {
                    let r = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Or right operand missing")?;
                    let l = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Or left operand missing")?;

                    if let (RuntimeValue::Boolean(a), RuntimeValue::Boolean(b)) = (l, r) {
                        self.stack.push(RuntimeValue::Boolean(a || b));
                    } else {
                        return error!(
                            "Runtime Error: OR (||) can only be applied to boolean values.",
                        );
                    }
                }

                OpCode::BuildArray(count) => {
                    let mut items = Vec::new();
                    for _ in 0..*count {
                        items.push(self.stack.pop().unwrap());
                    }
                    items.reverse();
                    // Wrap the generated vec in Rc::new(RefCell::new(...))
                    self.stack
                        .push(RuntimeValue::Array(Rc::new(RefCell::new(items))));
                }

                OpCode::CallMethod { name, arg_count } => {
                    let mut args = Vec::new();
                    for _ in 0..*arg_count {
                        args.push(
                            self.stack
                                .pop()
                                .ok_or("Interpreter Error: Missing argument for method call")?,
                        );
                    }
                    args.reverse();

                    let obj = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Missing object context")?;

                    if let Some(method_fn) = self.native_methods.get(name.as_str()) {
                        let result = method_fn(&obj, &args);
                        self.stack.push(result);
                    } else {
                        return error!(
                            "Runtime Error: Undefined method or type profile mismatch for this object instance",
                        );
                    }
                }

                OpCode::Jump(target) => {
                    self.ip = *target;
                }

                OpCode::JumpIfFalse(target) => {
                    let condition = self
                        .stack
                        .pop()
                        .ok_or("Interpreter Error: Missing jump condition")?;
                    if let RuntimeValue::Boolean(false) = condition {
                        self.ip = *target;
                    }
                }

                OpCode::CallFunction { name, arg_count } => {
                    if let Some(native_fn) = self.natives.get(name.as_str()) {
                        let mut args = Vec::new();
                        for _ in 0..*arg_count {
                            args.push(self.stack.pop().unwrap());
                        }
                        args.reverse();
                        let result = native_fn(&args);
                        self.stack.push(result);
                    } else {
                        let function_entry_address = match self.user_functions.get(name.as_str()) {
                            Some(&addr) => addr,
                            None => {
                                return error!(
                                    "Runtime Error: Attempted to call an undefined function target",
                                );
                            }
                        };

                        let new_base = self.stack.len() - *arg_count;
                        self.frames.push(CallFrame {
                            return_address: self.ip,
                            base: self.current_base,
                        });
                        self.current_base = new_base;
                        self.ip = function_entry_address;
                    }
                }

                OpCode::SubLocalInt(slot, k) => match &self.stack[self.current_base + *slot] {
                    RuntimeValue::Int(a) => self.stack.push(RuntimeValue::Int(a - k)),
                    RuntimeValue::Float(a) => self.stack.push(RuntimeValue::Float(a - (*k as f64))),
                    _ => return error!("Runtime Error: Invalid operand for subtraction (-)."),
                },

                OpCode::AddLocalInt(slot, k) => match &self.stack[self.current_base + *slot] {
                    RuntimeValue::Int(a) => self.stack.push(RuntimeValue::Int(a + k)),
                    RuntimeValue::Float(a) => self.stack.push(RuntimeValue::Float(a + (*k as f64))),
                    _ => return error!("Runtime Error: Invalid operand for addition (+)."),
                },

                OpCode::JumpIfLocalGtInt(slot, k, target) => {
                    let is_gt = match &self.stack[self.current_base + *slot] {
                        RuntimeValue::Int(a) => *a > *k,
                        RuntimeValue::Float(a) => *a > (*k as f64),
                        _ => return error!("Runtime Error: Comparisons demand numeric arguments."),
                    };
                    if is_gt {
                        self.ip = *target;
                    }
                }

                OpCode::BuildStruct(count) => {
                    let mut items = Vec::with_capacity(*count);
                    for _ in 0..*count {
                        items.push(self.stack.pop().unwrap());
                    }
                    items.reverse();
                    self.stack
                        .push(RuntimeValue::Struct(Rc::new(RefCell::new(items))));
                }
                OpCode::GetField(slot) => {
                    let RuntimeValue::Struct(ptr) = self.stack.pop().unwrap() else {
                        return error!("Runtime Error: Expected <struct> instance.");
                    };
                    let val = ptr.borrow()[*slot].clone();
                    self.stack.push(val);
                }
                OpCode::SetField(slot) => {
                    let val = self.stack.pop().unwrap();
                    let RuntimeValue::Struct(ptr) = self.stack.pop().unwrap() else {
                        return error!("Runtime Error: Expected <struct> instance.");
                    };
                    ptr.borrow_mut()[*slot] = val;
                }
                OpCode::BuildEnum { tag, arg_count } => {
                    let mut payload = Vec::with_capacity(*arg_count);
                    for _ in 0..*arg_count {
                        payload.push(self.stack.pop().unwrap());
                    }
                    payload.reverse();
                    self.stack.push(RuntimeValue::Enum { tag: *tag, payload });
                }
                OpCode::MatchEnum { tag, jump_if_not } => {
                    let target = self.stack.pop().unwrap();
                    if let RuntimeValue::Enum {
                        tag: actual_tag,
                        payload,
                    } = target
                    {
                        if actual_tag == *tag {
                            for item in payload {
                                self.stack.push(item);
                            }
                        } else {
                            self.ip = *jump_if_not;
                        }
                    } else {
                        self.ip = *jump_if_not;
                    }
                }

                OpCode::CallUserFunction { address, arg_count } => {
                    let new_base = self.stack.len() - *arg_count;
                    self.frames.push(CallFrame {
                        return_address: self.ip,
                        base: self.current_base,
                    });
                    self.current_base = new_base;
                    self.ip = *address;
                }

                OpCode::Return => {
                    if self.frames.len() <= 1 {
                        break;
                    }
                    let return_value = self.stack.pop().unwrap();
                    let completed_frame = self.frames.pop().unwrap();

                    // Wipe the callee's frame (arguments + locals) in one fast truncate!
                    self.stack.truncate(self.current_base);

                    self.current_base = completed_frame.base;
                    self.ip = completed_frame.return_address;
                    self.stack.push(return_value);
                }
            }

            if let Some(RuntimeValue::Error(_)) = self.stack.last() {
                if let Some(RuntimeValue::Error(msg)) = self.stack.pop() {
                    return Err(*msg);
                }
            }
        }
        Ok(())
    }
}
