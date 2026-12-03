mod bundler;
mod generator;
mod importer;
mod interpreter;
mod lexer;
mod nativefns;
mod nativemthds;
mod parser;
mod typechecker;

use generator::{Generator, OpCode};
use interpreter::Interpreter;
use lexer::{Lexer, Span};
use parser::Parser;
use typechecker::TypeChecker;

use std::collections::HashMap;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;

pub enum AppError {
    MissingFilename,
    FileNotFound(String),
    FileReadFailed(String),
    NoMainFunction,
    LexicalError { span: Span, message: String },
    SyntaxError { span: Span, message: String },
    TypeError { span: Span, message: String },
    CompileError { span: Span, message: String },
    RuntimeError { span: Span, message: String },
}

fn main() {
    // 1. Standalone Binary Mode
    if let Some(bundle_result) = bundler::load_embedded_bundle() {
        match bundle_result {
            Ok((bytecode, user_functions, line_table, files)) => {
                if let Err(err) = execute_bytecode(bytecode, user_functions, line_table) {
                    handle_error(err, &files);
                    std::process::exit(1);
                }
                return;
            }
            Err(msg) => {
                eprintln!("\x1B[1;31mBundle Error:\x1B[0m {}", msg);
                std::process::exit(1);
            }
        }
    }

    // 2. Normal CLI Mode
    let _ = File::create(".log");

    let args: Vec<String> = env::args().collect();
    let mut target_filename: Option<String> = None;
    let mut output_binary: Option<String> = None;
    let mut do_bytecode = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--bytecode" => do_bytecode = true,
            "-o" => {
                if i + 1 < args.len() {
                    output_binary = Some(args[i + 1].clone());
                    i += 1;
                }
            }
            "--version" => {
                println!(env!("CARGO_PKG_VERSION"));
                return;
            }
            _ => {
                if target_filename.is_none() {
                    target_filename = Some(args[i].clone());
                }
            }
        }
        i += 1;
    }

    let mut files: Vec<String> = target_filename.iter().cloned().collect();
    if let Err(err) = run_pipeline(
        target_filename.as_ref(),
        do_bytecode,
        output_binary.as_deref(),
        &mut files,
    ) {
        handle_error(err, &files);
        std::process::exit(1);
    }
}
fn run_pipeline(
    target_filename: Option<&String>,
    do_bytecode: bool,
    output_binary: Option<&str>,
    files: &mut Vec<String>,
) -> Result<(), AppError> {
    let target_filename = target_filename.ok_or(AppError::MissingFilename)?;
    let file_path = Path::new(target_filename);

    if !file_path.exists() {
        return Err(AppError::FileNotFound(file_path.display().to_string()));
    }

    let source_code = fs::read_to_string(target_filename)
        .map_err(|_| AppError::FileReadFailed(file_path.display().to_string()))?;
    let _ = log(&source_code);

    let lexer = Lexer::new(source_code, 0);
    let tokens = lexer.lex()?;
    let _ = log(&tokens);

    let mut parser = Parser::new(tokens);
    let raw_ast = parser.parse_program()?;
    let (ast, resolved_files) = importer::resolve_imports(file_path, target_filename, raw_ast)?;
    *files = resolved_files;
    let _ = log(&ast);

    TypeChecker::check(&ast)?;

    let (bytecode, user_functions, line_table) = Generator::compile(&ast)?;
    let _ = log(&bytecode);

    if do_bytecode {
        println!("{:?}", bytecode);
    }

    if let Some(out_path) = output_binary {
        bundler::build_executable(
            Path::new(out_path),
            &bytecode,
            &user_functions,
            &line_table,
            files,
        )
        .map_err(|msg| AppError::CompileError {
            span: Span {
                line: 0,
                column: 0,
                file_id: 0,
            },
            message: msg,
        })?;
        println!("Built standalone executable: {}", out_path);
        return Ok(());
    }

    execute_bytecode(bytecode, user_functions, line_table)
}

fn execute_bytecode(
    bytecode: Vec<OpCode>,
    user_functions: HashMap<String, usize>,
    line_table: Vec<(usize, Span)>,
) -> Result<(), AppError> {
    let native_functions = nativefns::get_native_registry();
    let native_methods = nativemthds::get_native_method_registry();

    let mut interpreter = Interpreter::new(
        bytecode,
        native_functions,
        native_methods,
        user_functions,
        line_table,
    );

    if let Some(&main_address) = interpreter.user_functions.get("main") {
        interpreter.ip = main_address;
    } else {
        return Err(AppError::NoMainFunction);
    }

    if let Err(error_message) = interpreter.run() {
        let span = interpreter.lookup_span();
        return Err(AppError::RuntimeError {
            span,
            message: error_message,
        });
    }
    Ok(())
}

fn format_loc(span: Span, files: &[String]) -> String {
    let fname = files
        .get(span.file_id)
        .map(|s| s.as_str())
        .unwrap_or("<unknown>");
    format!("{}, Line {}, Col {}", fname, span.line, span.column)
}

fn handle_error(err: AppError, files: &[String]) {
    match err {
        AppError::MissingFilename => {
            println!("Usage: tcodec [FLAGS] <filename.tc>");
            println!("\nFlags:");
            println!("  --bytecode        Print generated bytecode");
            println!("  -o <output_path>  Compile into a standalone executable");
        }
        AppError::FileNotFound(path) => {
            eprintln!(
                "\x1B[1;31m[ ERR ]\x1B[0m The specified file '{}' does not exist.",
                path
            );
        }
        AppError::FileReadFailed(path) => {
            eprintln!("\x1B[1;31m[ ERR ]\x1B[0m Failed to read the file: {}", path);
        }
        AppError::NoMainFunction => {
            eprintln!("\x1B[1;31mRuntime Error:\x1B[0m No 'main' function was found in the compiled program.");
        }
        AppError::LexicalError { span, message } => {
            eprintln!(
                "\x1B[1;31mLexical Error [{}]:\x1B[0m {}",
                format_loc(span, files),
                message
            );
        }
        AppError::SyntaxError { span, message } => {
            eprintln!(
                "\x1B[1;31mSyntax Error [{}]:\x1B[0m {}",
                format_loc(span, files),
                message
            );
        }
        AppError::TypeError { span, message } => {
            eprintln!(
                "\x1B[1;31mType Error [{}]:\x1B[0m {}",
                format_loc(span, files),
                message
            );
        }
        AppError::CompileError { span, message } => {
            eprintln!(
                "\x1B[1;31mCompile Error [{}]:\x1B[0m {}",
                format_loc(span, files),
                message
            );
        }
        AppError::RuntimeError { span, message } => {
            eprintln!(
                "\x1B[1;31mRuntime Error [{}]:\x1B[0m {}",
                format_loc(span, files),
                message
            );
        }
    }
}

fn log<T: std::fmt::Debug>(content: &T) -> std::io::Result<()> {
    let mut file = OpenOptions::new().append(true).open(".log")?;

    let clean_content = format!("{:#?}", content).replace("\\n", "\n");
    file.write_all(clean_content.as_bytes())?;
    Ok(())
}
