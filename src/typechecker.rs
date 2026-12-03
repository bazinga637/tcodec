use crate::parser::{
    BinaryOperator, Expression, ExpressionNode, LiteralValue, Program, Statement, StatementNode,
    UnaryOperator,
};
use std::collections::HashMap;
use std::fmt;

use crate::AppError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    Int,
    Float,
    String,
    Boolean,
    Array(Box<Type>),
    Nil,
    Struct(String),
    Enum(String),
    Undeclared, // Used for untyped fields that allow type inference
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Int => write!(f, "<int>"),
            Type::Float => write!(f, "<float>"),
            Type::String => write!(f, "<string>"),
            Type::Boolean => write!(f, "<bool>"),
            Type::Nil => write!(f, "<nil>"),
            Type::Array(inner) => write!(f, "<array[{}]>", inner),
            Type::Struct(name) => write!(f, "<struct {}>", name),
            Type::Enum(name) => write!(f, "<enum {}>", name),
            Type::Undeclared => write!(f, "<unknown type>"),
        }
    }
}

impl Type {
    pub fn is_valid_type_name(s: &str) -> bool {
        let cleaned = s.trim().to_lowercase();
        match cleaned.as_str() {
            "int" | "integer" | "float" | "double" | "decimal" | "string" | "str" | "boolean"
            | "bool" | "nil" | "null" | "none" | "void" | "" | "undeclared" => true,
            s if s.ends_with("[]") => Type::is_valid_type_name(&s[..s.len() - 2]),
            _ => false,
        }
    }

    pub fn from_str(s: &str) -> Self {
        let cleaned = s.trim().to_lowercase();

        match cleaned.as_str() {
            "int" | "integer" => Type::Int,
            "float" | "double" | "decimal" => Type::Float,
            "string" | "str" => Type::String,
            "boolean" | "bool" => Type::Boolean,
            "nil" | "null" | "none" => Type::Nil,
            "" | "undeclared" | "unknown" => Type::Undeclared,
            s if s.ends_with("[]") => {
                let inner = &s[..s.len() - 2];
                Type::Array(Box::new(Type::from_str(inner)))
            }
            _ => Type::Undeclared,
        }
    }
}

pub struct TypeScope {
    pub variables: HashMap<String, Type>,
}

pub struct TypeChecker {
    pub scopes: Vec<TypeScope>,
    pub loop_types: Vec<Option<Type>>,
    pub function_registry: HashMap<String, (Vec<Type>, Type)>, // Maps name -> (ParamTypes, ReturnType)
    pub current_return_type: Option<Type>,
    pub struct_defs: HashMap<String, HashMap<String, (usize, Type)>>,
    pub enum_defs: HashMap<String, HashMap<String, (usize, Vec<Type>)>>,
    pub method_mutability: HashMap<String, bool>,
}

impl TypeChecker {
    pub fn new() -> Self {
        let mut checker = Self {
            scopes: vec![TypeScope {
                variables: HashMap::new(),
            }],
            loop_types: Vec::new(),
            function_registry: HashMap::new(),
            current_return_type: None,
            struct_defs: HashMap::new(),
            enum_defs: HashMap::new(),
            method_mutability: HashMap::new(),
        };

        // Seed native standard library functions into the core environment
        checker.register_native_functions();
        checker
    }

    fn resolve_type(&self, s: &str) -> Option<Type> {
        let trimmed = s.trim();
        if trimmed.ends_with("[]") {
            return self
                .resolve_type(&trimmed[..trimmed.len() - 2])
                .map(|inner| Type::Array(Box::new(inner)));
        }
        if self.struct_defs.contains_key(trimmed) {
            return Some(Type::Struct(trimmed.to_string()));
        }
        if self.enum_defs.contains_key(trimmed) {
            return Some(Type::Enum(trimmed.to_string()));
        }
        if Type::is_valid_type_name(trimmed) {
            Some(Type::from_str(trimmed))
        } else {
            None
        }
    }

    fn register_native_functions(&mut self) {
        // format: (ParamTypes, ReturnType)
        self.function_registry
            .insert("print".to_string(), (vec![], Type::Nil)); // Variadic fallback
        self.function_registry
            .insert("readline".to_string(), (vec![], Type::String));
        self.function_registry
            .insert("len".to_string(), (vec![], Type::Int));
        self.function_registry.insert(
            "split".to_string(),
            (
                vec![Type::String, Type::String],
                Type::Array(Box::new(Type::String)),
            ),
        );
        self.function_registry
            .insert("to_number".to_string(), (vec![Type::String], Type::Float));
        self.function_registry
            .insert("panic".to_string(), (vec![Type::String], Type::Nil));
        self.function_registry
            .insert("type".to_string(), (vec![], Type::String));
        self.function_registry.insert(
            "range".to_string(),
            (vec![Type::Int, Type::Int], Type::Array(Box::new(Type::Int))),
        );
        self.function_registry.insert(
            "assert".to_string(),
            (vec![Type::Boolean, Type::String], Type::Nil),
        );
        self.function_registry
            .insert("exit".to_string(), (vec![Type::Int], Type::Nil));
        self.function_registry
            .insert("chr".to_string(), (vec![Type::Int], Type::String));
        self.function_registry
            .insert("ord".to_string(), (vec![Type::String], Type::Int));
        self.function_registry
            .insert("int".to_string(), (vec![], Type::Int));
        self.function_registry
            .insert("float".to_string(), (vec![], Type::Float));
        self.function_registry
            .insert("string".to_string(), (vec![], Type::String));
        self.function_registry.insert(
            "randint".to_string(),
            (vec![Type::Int, Type::Int], Type::Int),
        );
        self.function_registry
            .insert("randflt".to_string(), (vec![], Type::Float));
        self.function_registry
            .insert("clock".to_string(), (vec![], Type::Float));
        self.function_registry
            .insert("time_ms".to_string(), (vec![], Type::Float));
        self.function_registry
            .insert("sleep".to_string(), (vec![Type::Int], Type::Nil));
        self.function_registry.insert(
            "filewrite".to_string(),
            (vec![Type::String, Type::String], Type::Nil),
        );
        self.function_registry.insert(
            "fileappend".to_string(),
            (vec![Type::String, Type::String], Type::Nil),
        );
        self.function_registry
            .insert("fileread".to_string(), (vec![Type::String], Type::String));
        self.function_registry.insert(
            "fileexists".to_string(),
            (vec![Type::String], Type::Boolean),
        );
    }

    fn error(&self, message: &str, span: crate::lexer::Span) -> AppError {
        AppError::TypeError {
            span,
            message: message.to_string(),
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(TypeScope {
            variables: HashMap::new(),
        });
    }

    fn pop_scope(&mut self) {
        self.scopes
            .pop()
            .expect("Type Checker internal stack error: Scope underflow.");
    }

    fn resolve_variable_type(&self, name: &str) -> Option<Type> {
        for scope in self.scopes.iter().rev() {
            if let Some(t) = scope.variables.get(name) {
                return Some(t.clone());
            }
        }
        None
    }

    fn declare_variable(&mut self, name: String, t: Type) {
        if let Some(current_scope) = self.scopes.last_mut() {
            current_scope.variables.insert(name, t);
        }
    }

    // Primary entry point to type-check an entire Program AST pass
    pub fn check(program: &Program) -> Result<(), AppError> {
        let mut checker = TypeChecker::new();

        // Pass 1A: Pre-register struct and enum names
        for stmt in &program.body {
            match &stmt.kind {
                Statement::StructDeclaration { name, .. } => {
                    checker.struct_defs.insert(name.clone(), HashMap::new());
                }
                Statement::EnumDeclaration { name, .. } => {
                    checker.enum_defs.insert(name.clone(), HashMap::new());
                }
                _ => {}
            }
        }

        // Pass 1B: Populate struct fields, enum variants, functions, and impl methods
        for stmt in &program.body {
            match &stmt.kind {
                Statement::StructDeclaration { name, fields } => {
                    let mut field_map = HashMap::new();
                    for (idx, (fname, ftype_str)) in fields.iter().enumerate() {
                        let ftype = checker.resolve_type(ftype_str).ok_or_else(|| {
                            checker.error(
                                &format!(
                                    "Unknown type '{}' on field '{}.{}'.",
                                    ftype_str, name, fname
                                ),
                                stmt.span,
                            )
                        })?;
                        field_map.insert(fname.clone(), (idx, ftype));
                    }
                    checker.struct_defs.insert(name.clone(), field_map);
                }
                Statement::EnumDeclaration { name, variants } => {
                    let mut var_map = HashMap::new();
                    for (tag, (vname, ptypes_str)) in variants.iter().enumerate() {
                        let mut ptypes = Vec::new();
                        for pt_str in ptypes_str {
                            let pt = checker.resolve_type(pt_str).ok_or_else(|| {
                                checker.error(
                                    &format!(
                                        "Unknown type '{}' in enum variant '{}::{}'.",
                                        pt_str, name, vname
                                    ),
                                    stmt.span,
                                )
                            })?;
                            ptypes.push(pt);
                        }
                        var_map.insert(vname.clone(), (tag, ptypes));
                    }
                    checker.enum_defs.insert(name.clone(), var_map);
                }
                Statement::FunctionDeclaration {
                    name,
                    return_type,
                    params,
                    ..
                } => {
                    let ret_type = if return_type == "void" {
                        Type::Nil
                    } else {
                        checker.resolve_type(return_type).ok_or_else(|| {
                            checker.error(
                                &format!("Unknown return type '{}' on '{}'.", return_type, name),
                                stmt.span,
                            )
                        })?
                    };
                    let mut param_types = Vec::new();
                    for param in params {
                        let pt = checker.resolve_type(&param.param_type).ok_or_else(|| {
                            checker.error(
                                &format!(
                                    "Unknown type '{}' for parameter '{}'.",
                                    param.param_type, param.name
                                ),
                                param.span,
                            )
                        })?;
                        param_types.push(pt);
                    }
                    checker
                        .function_registry
                        .insert(name.clone(), (param_types, ret_type));
                }

                Statement::ImplBlock {
                    target_type,
                    methods,
                } => {
                    if !checker.struct_defs.contains_key(target_type) {
                        return Err(checker.error(
                            &format!("Cannot impl unknown struct '{}'.", target_type),
                            stmt.span,
                        ));
                    }
                    for m in methods {
                        if let Statement::FunctionDeclaration {
                            name,
                            return_type,
                            params,
                            ..
                        } = &m.kind
                        {
                            let mangled = format!("{}::{}", target_type, name);
                            let ret_type = if return_type == "void" {
                                Type::Nil
                            } else {
                                checker.resolve_type(return_type).ok_or_else(|| {
                                    checker.error(
                                        &format!(
                                            "Unknown return type '{}' on '{}'.",
                                            return_type, mangled
                                        ),
                                        m.span,
                                    )
                                })?
                            };
                            let mut param_types = Vec::new();
                            for (i, param) in params.iter().enumerate() {
                                if i == 0 && param.name == "self" {
                                    checker
                                        .method_mutability
                                        .insert(mangled.clone(), param.is_mutable);
                                    param_types.push(Type::Struct(target_type.clone()));
                                } else {
                                    let pt = checker.resolve_type(&param.param_type).ok_or_else(
                                        || {
                                            checker.error(
                                                &format!(
                                                    "Unknown type '{}' for parameter '{}'.",
                                                    param.param_type, param.name
                                                ),
                                                param.span,
                                            )
                                        },
                                    )?;
                                    param_types.push(pt);
                                }
                            }
                            checker
                                .function_registry
                                .insert(mangled, (param_types, ret_type));
                        }
                    }
                }
                _ => {}
            }
        }
        // Pass 2: Type-check all statements sequentially
        for stmt in &program.body {
            checker.check_statement(stmt)?;
        }
        Ok(())
    }

    pub fn check_statement(&mut self, stmt: &StatementNode) -> Result<(), AppError> {
        match &stmt.kind {
            Statement::VarDeclaration {
                name,
                var_type,
                initializer,
                is_mutable: _,
            } => {
                if var_type.trim().eq_ignore_ascii_case("void") {
                    return Err(self.error(
                        &format!("Variable '{}' cannot be declared with type 'void'.", name),
                        stmt.span,
                    ));
                }

                let declared_type = self.resolve_type(var_type).ok_or_else(|| {
                    self.error(
                        &format!("Unknown type '{}' for variable '{}'.", var_type, name),
                        stmt.span,
                    )
                })?;
                let inferred_type = self.infer_expression_type(initializer)?;

                let is_empty_array_init = matches!(
                    (&declared_type, &inferred_type),
                    (Type::Array(_), Type::Array(inner)) if **inner == Type::Undeclared
                );

                if declared_type == Type::Undeclared
                    && matches!(&inferred_type, Type::Array(inner) if **inner == Type::Undeclared)
                {
                    return Err(self.error(
                        &format!(
                            "Cannot infer type for empty array '{}'. Add a type annotation like `let {}: int[] = []`.",
                            name, name
                        ),
                        stmt.span,
                    ));
                }

                // Enforce structural type compatibility
                if declared_type != Type::Undeclared
                    && inferred_type != Type::Nil
                    && !is_empty_array_init
                    && declared_type != inferred_type
                {
                    return Err(self.error(
                        &format!(
                            "Mismatched types. Cannot initialize variable '{}' of type {} with value of type {}",
                            name, declared_type, inferred_type
                        ),
                        stmt.span,
                    ));
                }

                let final_type = if declared_type == Type::Undeclared {
                    inferred_type
                } else {
                    declared_type
                };
                self.declare_variable(name.clone(), final_type);
            }

            Statement::Assignment { name, value } => {
                let expected_type = match self.resolve_variable_type(name) {
                    Some(t) => t,
                    None => {
                        return Err(self.error(
                            &format!("Variable '{}' assigned before declaration.", name),
                            stmt.span,
                        ))
                    }
                };

                let assigned_type = self.infer_expression_type(value)?;

                let is_empty_array_assign = matches!(
                    (&expected_type, &assigned_type),
                    (Type::Array(_), Type::Array(inner)) if **inner == Type::Undeclared
                );

                if expected_type != Type::Undeclared
                    && assigned_type != Type::Nil
                    && !is_empty_array_assign
                    && expected_type != assigned_type
                {
                    return Err(self.error(
                        &format!(
                            "Type Mismatch: Cannot assign value of type {} to variable '{}' of type {}",
                            assigned_type, name, expected_type
                        ),
                        stmt.span,
                    ));
                }
            }

            Statement::CompoundAssignment {
                name,
                operator,
                value,
            } => {
                let expected_type = match self.resolve_variable_type(name) {
                    Some(t) => t,
                    None => {
                        return Err(self.error(
                            &format!("Variable '{}' assigned before declaration.", name),
                            stmt.span,
                        ))
                    }
                };

                let rhs_type = self.infer_expression_type(value)?;

                match operator {
                    crate::parser::CompoundOperator::Add if expected_type == Type::String => {
                        if rhs_type != Type::String && rhs_type != Type::Undeclared {
                            return Err(self.error(
                                &format!(
                                    "Cannot concatenate {} to <string> variable '{}'.",
                                    rhs_type, name
                                ),
                                stmt.span,
                            ));
                        }
                    }
                    _ => {
                        let is_lhs_num =
                            matches!(expected_type, Type::Int | Type::Float | Type::Undeclared);
                        let is_rhs_num =
                            matches!(rhs_type, Type::Int | Type::Float | Type::Undeclared);
                        if !is_lhs_num || !is_rhs_num {
                            return Err(self.error(
                                "Compound math assignment requires numeric operands.",
                                stmt.span,
                            ));
                        }
                    }
                }
            }

            Statement::CompoundIndexAssignment {
                target,
                index,
                operator: _,
                value,
            } => {
                let target_type = self.infer_expression_type(target)?;
                let index_type = self.infer_expression_type(index)?;
                let value_type = self.infer_expression_type(value)?;

                if index_type != Type::Int && index_type != Type::Undeclared {
                    return Err(self.error(
                        &format!("Array index must be of type <int>, found {}.", index_type),
                        index.span,
                    ));
                }

                match target_type {
                    Type::Array(inner) => {
                        if *inner != Type::Undeclared
                            && value_type != Type::Undeclared
                            && *inner != value_type
                        {
                            return Err(self.error(
                                &format!(
                                    "Cannot apply compound assignment of type {} to array of type <array[{}]>.",
                                    value_type, inner
                                ),
                                stmt.span,
                            ));
                        }
                    }
                    Type::Undeclared => {}
                    _ => {
                        return Err(self.error(
                            &format!("Cannot index-assign into non-array type {}.", target_type),
                            target.span,
                        ));
                    }
                }
            }

            Statement::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let cond_type = self.infer_expression_type(condition)?;
                if cond_type != Type::Boolean && cond_type != Type::Undeclared {
                    return Err(self.error(
                        "Condition inside 'if' statement must evaluate to a Boolean context.",
                        stmt.span,
                    ));
                }
                self.check_statement(then_branch)?;
                if let Some(else_stmt) = else_branch {
                    self.check_statement(else_stmt)?;
                }
            }

            Statement::Block(statements) => {
                self.push_scope();
                for sub_stmt in statements {
                    self.check_statement(sub_stmt)?;
                }
                self.pop_scope();
            }

            Statement::FunctionDeclaration {
                name: _,
                return_type,
                params,
                body,
            } => {
                self.push_scope();
                let prev_return_type = self.current_return_type.clone();
                self.current_return_type = Some(if return_type == "void" {
                    Type::Nil
                } else {
                    self.resolve_type(return_type).unwrap_or(Type::Undeclared)
                });

                for param in params {
                    if param.name == "self" {
                        continue; // Already declared by ImplBlock
                    }
                    if self
                        .scopes
                        .last()
                        .unwrap()
                        .variables
                        .contains_key(&param.name)
                    {
                        return Err(self.error(
                            &format!("Duplicate parameter name '{}'.", param.name),
                            param.span,
                        ));
                    }
                    let p_type = self.resolve_type(&param.param_type).ok_or_else(|| {
                        self.error(
                            &format!(
                                "Unknown type '{}' for parameter '{}'.",
                                param.param_type, param.name
                            ),
                            param.span,
                        )
                    })?;
                    self.declare_variable(param.name.clone(), p_type);
                }

                for sub_stmt in body {
                    self.check_statement(sub_stmt)?;
                }
                self.current_return_type = prev_return_type;
                self.pop_scope();
            }

            Statement::Match {
                target,
                cases,
                default_branch,
            } => {
                let target_type = self.infer_expression_type(target)?;
                for case in cases {
                    if let Type::Enum(ref ename) = target_type {
                        let variants = self.enum_defs.get(ename).cloned().ok_or_else(|| {
                            self.error(&format!("Unknown enum '{}'.", ename), target.span)
                        })?;

                        match &case.pattern.kind {
                            Expression::Path {
                                target: p_enum,
                                member,
                            } => {
                                if p_enum != ename {
                                    return Err(self.error(
                                        &format!(
                                            "Expected variant of enum '{}', found '{}'.",
                                            ename, p_enum
                                        ),
                                        case.pattern.span,
                                    ));
                                }
                                let (_, ptypes) = variants.get(member).ok_or_else(|| {
                                    self.error(
                                        &format!("Enum '{}' has no variant '{}'.", ename, member),
                                        case.pattern.span,
                                    )
                                })?;
                                if !ptypes.is_empty() {
                                    return Err(self.error(
                                        &format!(
                                            "Variant '{}::{}' expects {} payload binding(s).",
                                            ename,
                                            member,
                                            ptypes.len()
                                        ),
                                        case.pattern.span,
                                    ));
                                }
                                self.check_statement(&case.body)?;
                            }
                            Expression::Call { callee, arguments } => {
                                if let Expression::Path {
                                    target: p_enum,
                                    member,
                                } = &callee.kind
                                {
                                    if p_enum != ename {
                                        return Err(self.error(
                                            &format!(
                                                "Expected variant of enum '{}', found '{}'.",
                                                ename, p_enum
                                            ),
                                            case.pattern.span,
                                        ));
                                    }
                                    let (_, ptypes) = variants.get(member).ok_or_else(|| {
                                        self.error(
                                            &format!(
                                                "Enum '{}' has no variant '{}'.",
                                                ename, member
                                            ),
                                            case.pattern.span,
                                        )
                                    })?;
                                    if arguments.len() != ptypes.len() {
                                        return Err(self.error(
                                            &format!(
                                                "Variant '{}::{}' has {} payload field(s), but {} binding(s) were given.",
                                                ename, member, ptypes.len(), arguments.len()
                                            ),
                                            case.pattern.span,
                                        ));
                                    }
                                    self.push_scope();
                                    for (arg, ptype) in arguments.iter().zip(ptypes.iter()) {
                                        if let Expression::Variable { name } = &arg.kind {
                                            self.declare_variable(name.clone(), ptype.clone());
                                        } else {
                                            return Err(self.error(
                                                "Enum match pattern arguments must be variable names.",
                                                arg.span,
                                            ));
                                        }
                                    }
                                    self.check_statement(&case.body)?;
                                    self.pop_scope();
                                } else {
                                    return Err(self
                                        .error("Invalid enum match pattern.", case.pattern.span));
                                }
                            }
                            _ => {
                                return Err(self.error(
                                    &format!("Expected enum variant pattern for '{}'.", ename),
                                    case.pattern.span,
                                ));
                            }
                        }
                        continue;
                    }

                    let pattern_type = self.infer_expression_type(&case.pattern)?;
                    if target_type != Type::Undeclared
                        && pattern_type != Type::Undeclared
                        && target_type != pattern_type
                    {
                        return Err(self.error(
                            &format!(
                                "Match pattern type {} mismatches structural target evaluation type {}",
                                pattern_type, target_type
                            ),
                            case.pattern.span,
                        ));
                    }
                    self.check_statement(&case.body)?;
                }
                if let Some(default_stmt) = default_branch {
                    self.check_statement(default_stmt)?;
                }
            }

            Statement::Expression(expr) => {
                self.infer_expression_type(expr)?;
            }

            Statement::IndexAssignment {
                target,
                index,
                value,
            } => {
                let target_type = self.infer_expression_type(target)?;
                let index_type = self.infer_expression_type(index)?;
                let value_type = self.infer_expression_type(value)?;

                if index_type != Type::Int && index_type != Type::Undeclared {
                    return Err(self.error(
                        &format!("Array index must be of type <int>, found {}.", index_type),
                        index.span,
                    ));
                }

                match target_type {
                    Type::Array(inner) => {
                        if *inner != Type::Undeclared
                            && value_type != Type::Nil
                            && *inner != value_type
                        {
                            return Err(self.error(
                                &format!(
                                    "Cannot assign value of type {} to array of type <array[{}]>.",
                                    value_type, inner
                                ),
                                stmt.span,
                            ));
                        }
                    }
                    Type::Undeclared => {}
                    _ => {
                        return Err(self.error(
                            &format!("Cannot index-assign into non-array type {}.", target_type),
                            target.span,
                        ));
                    }
                }
            }

            Statement::StructDeclaration { .. }
            | Statement::EnumDeclaration { .. }
            | Statement::Import(_) => {}

            Statement::ImplBlock {
                target_type,
                methods,
            } => {
                for method in methods {
                    self.push_scope();
                    self.declare_variable("self".to_string(), Type::Struct(target_type.clone()));
                    self.check_statement(method)?;
                    self.pop_scope();
                }
            }

            Statement::FieldAssignment {
                target,
                field,
                value,
            } => {
                let target_type = self.infer_expression_type(target)?;
                let value_type = self.infer_expression_type(value)?;

                if let Type::Struct(sname) = target_type {
                    let fields = self.struct_defs.get(&sname).cloned().ok_or_else(|| {
                        self.error(&format!("Unknown struct '{}'.", sname), target.span)
                    })?;
                    let (_, expected_type) = fields.get(field).ok_or_else(|| {
                        self.error(
                            &format!("Struct '{}' has no field '{}'.", sname, field),
                            stmt.span,
                        )
                    })?;
                    if *expected_type != Type::Undeclared
                        && value_type != Type::Nil
                        && *expected_type != value_type
                    {
                        return Err(self.error(
                            &format!(
                                "Cannot assign {} to field '{}.{}' of type {}.",
                                value_type, sname, field, expected_type
                            ),
                            stmt.span,
                        ));
                    }
                } else if target_type != Type::Undeclared {
                    return Err(self.error(
                        &format!(
                            "Cannot access field '{}' on non-struct type {}.",
                            field, target_type
                        ),
                        target.span,
                    ));
                }
            }

            Statement::CompoundFieldAssignment {
                target,
                field,
                operator: _,
                value,
            } => {
                let target_type = self.infer_expression_type(target)?;
                let value_type = self.infer_expression_type(value)?;

                if let Type::Struct(sname) = target_type {
                    let fields = self.struct_defs.get(&sname).cloned().ok_or_else(|| {
                        self.error(&format!("Unknown struct '{}'.", sname), target.span)
                    })?;
                    let (_, expected_type) = fields.get(field).ok_or_else(|| {
                        self.error(
                            &format!("Struct '{}' has no field '{}'.", sname, field),
                            stmt.span,
                        )
                    })?;
                    if *expected_type != Type::Undeclared
                        && value_type != Type::Undeclared
                        && *expected_type != value_type
                    {
                        return Err(self.error(
                            &format!(
                                "Cannot apply compound assignment of {} to field '{}.{}' of type {}.",
                                value_type, sname, field, expected_type
                            ),
                            stmt.span,
                        ));
                    }
                }
            }

            Statement::Return(maybe_expr) => {
                let actual_type = if let Some(expr) = maybe_expr {
                    self.infer_expression_type(expr)?
                } else {
                    Type::Nil
                };

                if let Some(expected_ret) = &self.current_return_type {
                    if *expected_ret != Type::Undeclared && *expected_ret != actual_type {
                        return Err(self.error(
                            &format!(
                                "Return type mismatch: expected {}, found {}.",
                                expected_ret, actual_type
                            ),
                            stmt.span,
                        ));
                    }
                }
            }

            Statement::Break(maybe_expr) => {
                let break_type = if let Some(expr) = maybe_expr {
                    self.infer_expression_type(expr)?
                } else {
                    Type::Nil
                };

                if let Some(current_loop) = self.loop_types.last_mut() {
                    match current_loop {
                        None => *current_loop = Some(break_type),
                        Some(expected)
                            if *expected != Type::Undeclared
                                && break_type != Type::Undeclared
                                && *expected != break_type =>
                        {
                            let msg = format!(
                                "Mismatched break types: expected {}, found {}",
                                expected, break_type
                            );
                            return Err(self.error(&msg, stmt.span));
                        }
                        _ => {}
                    }
                } else {
                    return Err(self.error("Cannot use 'break' outside of a loop.", stmt.span));
                }
            }

            Statement::Continue => {
                if self.loop_types.is_empty() {
                    return Err(self.error("Cannot use 'continue' outside of a loop.", stmt.span));
                }
            }
        }
        Ok(())
    }

    pub fn infer_expression_type(&mut self, expr: &ExpressionNode) -> Result<Type, AppError> {
        match &expr.kind {
            Expression::Literal(lit) => match lit {
                LiteralValue::Int(_) => Ok(Type::Int),
                LiteralValue::Float(_) => Ok(Type::Float),
                LiteralValue::String(_) => Ok(Type::String),
                LiteralValue::Boolean(_) => Ok(Type::Boolean),
                LiteralValue::Nil => Ok(Type::Nil),
            },

            Expression::Variable { name, .. } => {
                Ok(self.resolve_variable_type(name).unwrap_or(Type::Undeclared))
            }

            Expression::Binary {
                operator,
                left,
                right,
            } => {
                let left_type = self.infer_expression_type(left)?;
                let right_type = self.infer_expression_type(right)?;

                match operator {
                    BinaryOperator::Add => {
                        if left_type == Type::String || right_type == Type::String {
                            Ok(Type::String) // Support string concatenation safely
                        } else {
                            let is_left_numeric =
                                matches!(left_type, Type::Int | Type::Float | Type::Undeclared);
                            let is_right_numeric =
                                matches!(right_type, Type::Int | Type::Float | Type::Undeclared);

                            if !is_left_numeric {
                                return Err(self.error(
                                    "Mathematical equations require numeric terms.",
                                    left.span,
                                ));
                            }
                            if !is_right_numeric {
                                return Err(self.error(
                                    "Mathematical equations require numeric terms.",
                                    right.span,
                                ));
                            }

                            if left_type == Type::Float || right_type == Type::Float {
                                Ok(Type::Float)
                            } else {
                                Ok(Type::Int)
                            }
                        }
                    }

                    BinaryOperator::Sub
                    | BinaryOperator::Mul
                    | BinaryOperator::Div
                    | BinaryOperator::Mod => {
                        let is_left_numeric =
                            matches!(left_type, Type::Int | Type::Float | Type::Undeclared);
                        let is_right_numeric =
                            matches!(right_type, Type::Int | Type::Float | Type::Undeclared);

                        if !is_left_numeric {
                            return Err(self.error(
                                "Mathematical equations require numeric terms.",
                                left.span,
                            ));
                        }
                        if !is_right_numeric {
                            return Err(self.error(
                                "Mathematical equations require numeric terms.",
                                right.span,
                            ));
                        }

                        if left_type == Type::Float || right_type == Type::Float {
                            Ok(Type::Float)
                        } else {
                            Ok(Type::Int)
                        }
                    }

                    BinaryOperator::Equal | BinaryOperator::NotEqual => Ok(Type::Boolean),

                    BinaryOperator::LessThan
                    | BinaryOperator::GreaterThan
                    | BinaryOperator::LessEqual
                    | BinaryOperator::GreaterEqual => Ok(Type::Boolean),

                    BinaryOperator::And | BinaryOperator::Or => {
                        if left_type != Type::Boolean && left_type != Type::Undeclared {
                            return Err(self.error(
                                "Logical short-circuit operators demand boolean conditions.",
                                left.span,
                            ));
                        }
                        if right_type != Type::Boolean && right_type != Type::Undeclared {
                            return Err(self.error(
                                "Logical short-circuit operators demand boolean conditions.",
                                right.span,
                            ));
                        }
                        Ok(Type::Boolean)
                    }
                }
            }

            Expression::Unary { operator, right } => {
                let right_type = self.infer_expression_type(right)?;
                match operator {
                    UnaryOperator::Minus => {
                        let is_numeric =
                            matches!(right_type, Type::Int | Type::Float | Type::Undeclared);
                        if !is_numeric {
                            return Err(self.error(
                                "Arithmetic numeric negation (-) demands a number constraint.",
                                right.span,
                            ));
                        }
                        Ok(right_type) // Preserves the exact inner numeric type (<int> stays <int>, <float> stays <float>)
                    }

                    UnaryOperator::Not => {
                        if right_type != Type::Boolean && right_type != Type::Undeclared {
                            return Err(self.error(
                                "Logical inversion (!) demands a valid boolean evaluation.",
                                right.span,
                            ));
                        }
                        Ok(Type::Boolean)
                    }
                }
            }

            Expression::Array(elements) => {
                let mut expected_element_type = Type::Undeclared;

                for elem in elements {
                    let elem_type = self.infer_expression_type(elem)?;

                    if elem_type == Type::Undeclared {
                        continue;
                    }

                    if expected_element_type == Type::Undeclared {
                        expected_element_type = elem_type;
                    } else if expected_element_type != elem_type {
                        return Err(self.error(
                            &format!(
                                "Mismatched array element types: expected {}, found {}.",
                                expected_element_type, elem_type
                            ),
                            elem.span,
                        ));
                    }
                }

                Ok(Type::Array(Box::new(expected_element_type)))
            }

            Expression::Call { callee, arguments } => {
                // Method validation (e.g. x.get(0))
                if let Expression::Get { object, name } = &callee.kind {
                    let obj_type = self.infer_expression_type(object)?;

                    if let Type::Struct(sname) = obj_type {
                        let mangled = format!("{}::{}", sname, name);
                        let (param_types, return_type) = self
                            .function_registry
                            .get(&mangled)
                            .cloned()
                            .ok_or_else(|| {
                                self.error(
                                    &format!("Struct '{}' has no method '{}'.", sname, name),
                                    expr.span,
                                )
                            })?;
                        let expected_args = &param_types[1..]; // skip `self`
                        if arguments.len() != expected_args.len() {
                            return Err(self.error(
                                &format!(
                                    "Method '{}' expects {} argument(s), found {}.",
                                    mangled,
                                    expected_args.len(),
                                    arguments.len()
                                ),
                                expr.span,
                            ));
                        }
                        for (arg, exp) in arguments.iter().zip(expected_args.iter()) {
                            let act = self.infer_expression_type(arg)?;
                            if *exp != Type::Undeclared && act != Type::Undeclared && *exp != act {
                                return Err(self.error(
                                    &format!(
                                        "Argument mismatch in '{}': expected {}, found {}.",
                                        mangled, exp, act
                                    ),
                                    arg.span,
                                ));
                            }
                        }
                        return Ok(return_type);
                    }

                    match name.as_str() {
                        "append" | "clear" | "remove" | "pop" => {
                            if let Type::Array(_) = obj_type {} else if obj_type != Type::Undeclared {
                                return Err(self.error("Method Error: Mutation arrays operations can only target Array profiles.", expr.span));
                            }
                            Ok(Type::Nil)
                        }

                        "get" => {
                            match obj_type {
                                Type::Array(inner) => Ok(*inner),
                                Type::String => Ok(Type::String),
                                Type::Undeclared => Ok(Type::Undeclared),
                                _ => Err(self.error("Method Error: .get() requires an active Array or String context layout.", expr.span)),
                            }
                        }

                        "expect" => Ok(obj_type), // Passes structural tracking through
                        "is_numeric" | "contains" | "starts_with" | "ends_with" => Ok(Type::Boolean),
                        "trim" => Ok(Type::String),
                        "join" => Ok(Type::String),
                        _ => Ok(Type::Undeclared),
                    }
                } else if let Expression::Variable { name, .. } = &callee.kind {
                    if let Some((param_types, return_type)) =
                        self.function_registry.get(name).cloned()
                    {
                        // Skip strict arg count check for variadic natives like print/type/int/float/string
                        let is_variadic = matches!(
                            name.as_str(),
                            "print"
                                | "type"
                                | "int"
                                | "float"
                                | "string"
                                | "len"
                                | "randflt"
                                | "assert"
                        );

                        if !is_variadic && arguments.len() != param_types.len() {
                            return Err(self.error(
                                &format!(
                                    "Function '{}' expects {} argument(s), but {} were provided.",
                                    name,
                                    param_types.len(),
                                    arguments.len()
                                ),
                                expr.span,
                            ));
                        }

                        for (arg_expr, expected_type) in arguments.iter().zip(param_types.iter()) {
                            let actual_type = self.infer_expression_type(arg_expr)?;
                            if *expected_type != Type::Undeclared
                                && actual_type != Type::Undeclared
                                && *expected_type != actual_type
                            {
                                return Err(self.error(
                                    &format!(
                                        "Argument type mismatch in call to '{}': expected {}, found {}.",
                                        name, expected_type, actual_type
                                    ),
                                    arg_expr.span,
                                ));
                            }
                        }

                        Ok(return_type)
                    } else {
                        Err(self.error(
                            &format!("Call to undefined function '{}'.", name),
                            expr.span,
                        ))
                    }
                } else if let Expression::Path { target, member } = &callee.kind {
                    if let Some(variants) = self.enum_defs.get(target).cloned() {
                        let (_, ptypes) = variants.get(member).ok_or_else(|| {
                            self.error(
                                &format!("Enum '{}' has no variant '{}'.", target, member),
                                expr.span,
                            )
                        })?;
                        if arguments.len() != ptypes.len() {
                            return Err(self.error(
                                &format!(
                                    "Variant '{}::{}' expects {} argument(s), found {}.",
                                    target,
                                    member,
                                    ptypes.len(),
                                    arguments.len()
                                ),
                                expr.span,
                            ));
                        }
                        for (arg, exp) in arguments.iter().zip(ptypes.iter()) {
                            let act = self.infer_expression_type(arg)?;
                            if *exp != Type::Undeclared && act != Type::Undeclared && *exp != act {
                                return Err(self.error(
                                    &format!(
                                        "Payload mismatch in '{}::{}': expected {}, found {}.",
                                        target, member, exp, act
                                    ),
                                    arg.span,
                                ));
                            }
                        }
                        Ok(Type::Enum(target.clone()))
                    } else {
                        let mangled = format!("{}::{}", target, member);
                        let (param_types, return_type) = self
                            .function_registry
                            .get(&mangled)
                            .cloned()
                            .ok_or_else(|| {
                                self.error(
                                    &format!("Undefined associated function '{}'.", mangled),
                                    expr.span,
                                )
                            })?;
                        if arguments.len() != param_types.len() {
                            return Err(self.error(
                                &format!(
                                    "Function '{}' expects {} argument(s), found {}.",
                                    mangled,
                                    param_types.len(),
                                    arguments.len()
                                ),
                                expr.span,
                            ));
                        }
                        for (arg, exp) in arguments.iter().zip(param_types.iter()) {
                            let act = self.infer_expression_type(arg)?;
                            if *exp != Type::Undeclared && act != Type::Undeclared && *exp != act {
                                return Err(self.error(
                                    &format!(
                                        "Argument mismatch in '{}': expected {}, found {}.",
                                        mangled, exp, act
                                    ),
                                    arg.span,
                                ));
                            }
                        }
                        Ok(return_type)
                    }
                } else {
                    Ok(Type::Undeclared)
                }
            }

            Expression::While { condition, body } => {
                let cond_type = self.infer_expression_type(condition)?;
                if cond_type != Type::Boolean && cond_type != Type::Undeclared {
                    return Err(self.error(
                        "Condition inside 'while' loop guard must evaluate to a Boolean context.",
                        expr.span,
                    ));
                }

                self.loop_types.push(None);
                self.check_statement(body)?;
                let resolved_type = self.loop_types.pop().unwrap().unwrap_or(Type::Nil);
                Ok(resolved_type)
            }

            Expression::For {
                item_name,
                iterable,
                body,
            } => {
                let iter_type = self.infer_expression_type(iterable)?;
                let element_type = match iter_type {
                    Type::Array(inner) => *inner,
                    Type::String => Type::String, // Iterating strings yields characters
                    Type::Undeclared => Type::Undeclared,
                    _ => {
                        return Err(self.error(
                            "Invalid Collection: 'for' loops can only iterate through Array or String elements.",
                            expr.span,
                        ))
                    }
                };

                self.push_scope();
                self.declare_variable(item_name.clone(), element_type);
                self.loop_types.push(None);

                self.check_statement(body)?;

                let resolved_type = self.loop_types.pop().unwrap().unwrap_or(Type::Nil);
                self.pop_scope();
                Ok(resolved_type)
            }

            Expression::Index { object, index } => {
                let obj_type = self.infer_expression_type(object)?;
                let idx_type = self.infer_expression_type(index)?;

                if idx_type != Type::Int && idx_type != Type::Undeclared {
                    return Err(self.error(
                        &format!("Index must be of type <int>, found {}.", idx_type),
                        index.span,
                    ));
                }

                match obj_type {
                    Type::Array(inner) => Ok(*inner),
                    Type::String => Ok(Type::String),
                    Type::Undeclared => Ok(Type::Undeclared),
                    _ => Err(self.error(
                        &format!("Type {} cannot be indexed with '[]'.", obj_type),
                        object.span,
                    )),
                }
            }

            Expression::Get { object, name } => {
                let obj_type = self.infer_expression_type(object)?;
                if let Type::Struct(sname) = obj_type {
                    let fields = self.struct_defs.get(&sname).ok_or_else(|| {
                        self.error(&format!("Unknown struct '{}'.", sname), object.span)
                    })?;
                    let (_, ftype) = fields.get(name).ok_or_else(|| {
                        self.error(
                            &format!("Struct '{}' has no field '{}'.", sname, name),
                            expr.span,
                        )
                    })?;
                    Ok(ftype.clone())
                } else {
                    Ok(Type::Undeclared)
                }
            }

            Expression::StructInit { name, fields } => {
                let def =
                    self.struct_defs.get(name).cloned().ok_or_else(|| {
                        self.error(&format!("Unknown struct '{}'.", name), expr.span)
                    })?;

                if fields.len() != def.len() {
                    return Err(self.error(
                        &format!(
                            "Struct '{}' expects {} field(s), but {} were provided.",
                            name,
                            def.len(),
                            fields.len()
                        ),
                        expr.span,
                    ));
                }

                for (fname, fexpr) in fields {
                    let actual_type = self.infer_expression_type(fexpr)?;
                    let (_, expected_type) = def.get(fname).ok_or_else(|| {
                        self.error(
                            &format!("Struct '{}' has no field '{}'.", name, fname),
                            fexpr.span,
                        )
                    })?;
                    if *expected_type != Type::Undeclared
                        && actual_type != Type::Nil
                        && *expected_type != actual_type
                    {
                        return Err(self.error(
                            &format!(
                                "Field '{}.{}' expects {}, found {}.",
                                name, fname, expected_type, actual_type
                            ),
                            fexpr.span,
                        ));
                    }
                }
                Ok(Type::Struct(name.clone()))
            }

            Expression::Path { target, member } => {
                if let Some(variants) = self.enum_defs.get(target) {
                    let (_, ptypes) = variants.get(member).ok_or_else(|| {
                        self.error(
                            &format!("Enum '{}' has no variant '{}'.", target, member),
                            expr.span,
                        )
                    })?;
                    if !ptypes.is_empty() {
                        return Err(self.error(
                            &format!(
                                "Variant '{}::{}' requires {} argument(s).",
                                target,
                                member,
                                ptypes.len()
                            ),
                            expr.span,
                        ));
                    }
                    Ok(Type::Enum(target.clone()))
                } else {
                    Ok(Type::Undeclared)
                }
            }
        }
    }
}
