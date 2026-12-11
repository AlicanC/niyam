//! ndl-lsp            serve the Language Server Protocol over stdin and stdout
//! ndl-lsp --stdio    the same (editors often pass it)
//! ndl-lsp fmt FILE…  format NDL files in place
//! ndl-lsp fmt --check FILE…  list files that aren't formatted, and fail if there are any

use std::process::ExitCode;

const USAGE: &str = "usage: ndl-lsp [--stdio] | ndl-lsp fmt [--check] FILE…";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] | ["--stdio"] => serve(),
        ["--version"] => {
            println!("ndl-lsp {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        ["fmt", "--check", files @ ..] if !files.is_empty() => fmt(files, true),
        ["fmt", files @ ..] if !files.is_empty() => fmt(files, false),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::FAILURE
        }
    }
}

fn serve() -> ExitCode {
    let (connection, threads) = lsp_server::Connection::stdio();
    let result = ndl_lsp::server::run(&connection);
    drop(connection);
    match result.map(|()| threads.join()) {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(error)) => fail(&error),
        Err(error) => fail(&*error),
    }
}

fn fmt(files: &[&str], check: bool) -> ExitCode {
    let mut ok = true;
    for file in files {
        let result = std::fs::read_to_string(file)
            .map_err(|e| e.to_string())
            .and_then(|source| {
                let formatted = ndl_lsp::format::format(&source)
                    .ok_or_else(|| "has syntax errors; not formatted".to_owned())?;
                if formatted == source {
                    return Ok(());
                }
                if check {
                    println!("{file}");
                    ok = false;
                    Ok(())
                } else {
                    std::fs::write(file, formatted).map_err(|e| e.to_string())
                }
            });
        if let Err(error) = result {
            eprintln!("ndl-lsp: {file}: {error}");
            ok = false;
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn fail(error: &dyn std::fmt::Display) -> ExitCode {
    eprintln!("ndl-lsp: {error}");
    ExitCode::FAILURE
}
