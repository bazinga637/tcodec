use crate::lexer::{Lexer, Span};
use crate::parser::{Parser, Program, Statement, StatementNode};
use crate::AppError;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

fn get_stdlib_source(module_name: &str) -> Option<&'static str> {
    match module_name {
        //"math" => Some(include_str!("../stdlib/math.tc")),
        _ => None,
    }
}

pub fn resolve_imports(
    entry_path: &Path,
    entry_display_name: &str,
    program: Program,
) -> Result<(Program, Vec<String>), AppError> {
    let canonical_entry = fs::canonicalize(entry_path).map_err(|_| AppError::CompileError {
        span: Span {
            file_id: 0,
            line: 0,
            column: 0,
        },
        message: format!(
            "Failed to resolve entry file path '{}'.",
            entry_path.display()
        ),
    })?;

    let mut files = vec![entry_display_name.to_string()];
    let mut visited = HashSet::new();
    let mut active_stack = HashSet::new();

    visited.insert(canonical_entry.clone());
    active_stack.insert(canonical_entry.clone());

    let merged_body = resolve_statements(
        &canonical_entry,
        program.body,
        &mut files,
        &mut visited,
        &mut active_stack,
        true,
    )?;

    Ok((Program { body: merged_body }, files))
}

fn resolve_statements(
    current_file: &Path,
    statements: Vec<StatementNode>,
    files: &mut Vec<String>,
    visited: &mut HashSet<PathBuf>,
    active_stack: &mut HashSet<PathBuf>,
    is_entry_file: bool,
) -> Result<Vec<StatementNode>, AppError> {
    let base_dir = current_file.parent().unwrap_or_else(|| Path::new("."));
    let mut output = Vec::new();

    for stmt in statements {
        match stmt.kind {
            Statement::Import(rel_path) => {
                if let Some(std_name) = rel_path.strip_prefix("std:") {
                    let std_key = PathBuf::from(format!("__std__:{}", std_name));
                    if visited.contains(&std_key) {
                        continue;
                    }
                    let Some(source) = get_stdlib_source(std_name) else {
                        return Err(AppError::CompileError {
                            span: stmt.span,
                            message: format!("Unknown standard library module 'std:{}'.", std_name),
                        });
                    };

                    visited.insert(std_key);
                    let new_file_id = files.len();
                    files.push(format!("std:{}", std_name));

                    let tokens = Lexer::new(source.to_string(), new_file_id).lex()?;
                    let imported_ast = Parser::new(tokens).parse_program()?;
                    let resolved_imported = resolve_statements(
                        current_file,
                        imported_ast.body,
                        files,
                        visited,
                        active_stack,
                        false,
                    )?;
                    output.extend(resolved_imported);
                    continue;
                }

                let target_path = base_dir.join(&rel_path);
                if !target_path.exists() {
                    return Err(AppError::CompileError {
                        span: stmt.span,
                        message: format!(
                            "Imported file '{}' not found (resolved from '{}').",
                            rel_path,
                            current_file.display()
                        ),
                    });
                }

                let canonical_target =
                    fs::canonicalize(&target_path).map_err(|_| AppError::CompileError {
                        span: stmt.span,
                        message: format!("Failed to canonicalize import path '{}'.", rel_path),
                    })?;

                if active_stack.contains(&canonical_target) {
                    return Err(AppError::CompileError {
                        span: stmt.span,
                        message: format!("Circular import detected involving '{}'.", rel_path),
                    });
                }

                if visited.contains(&canonical_target) {
                    continue;
                }

                visited.insert(canonical_target.clone());
                active_stack.insert(canonical_target.clone());

                let source =
                    fs::read_to_string(&canonical_target).map_err(|_| AppError::CompileError {
                        span: stmt.span,
                        message: format!("Failed to read imported file '{}'.", rel_path),
                    })?;

                let new_file_id = files.len();
                files.push(rel_path.clone());

                let tokens = Lexer::new(source, new_file_id).lex()?;
                let imported_ast = Parser::new(tokens).parse_program()?;

                let resolved_imported = resolve_statements(
                    &canonical_target,
                    imported_ast.body,
                    files,
                    visited,
                    active_stack,
                    false,
                )?;

                active_stack.remove(&canonical_target);
                output.extend(resolved_imported);
            }

            Statement::FunctionDeclaration { ref name, .. } if !is_entry_file && name == "main" => {
            }

            other_kind => {
                if !is_entry_file
                    && !matches!(
                        other_kind,
                        Statement::FunctionDeclaration { .. }
                            | Statement::StructDeclaration { .. }
                            | Statement::ImplBlock { .. }
                            | Statement::EnumDeclaration { .. }
                    )
                {
                    return Err(AppError::CompileError {
                        span: stmt.span,
                        message: "Only 'fn', 'struct', 'impl', 'enum', and 'import' statements are allowed at the top level of imported files.".to_string(),
                    });
                }

                output.push(StatementNode {
                    span: stmt.span,
                    kind: other_kind,
                });
            }
        }
    }

    Ok(output)
}
