use std::io::{self, BufReader, BufWriter};
use std::path::{Path, PathBuf};

use heron_mcp::rpc::{handle_line, read_input_line, write_response, InputLine};
use heron_mcp::server::Server;
use serde_json::json;

fn main() {
    match run() {
        Ok(()) => {}
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}

fn run() -> Result<(), String> {
    let (root, data_dir, allow_write) = configuration()?;
    let server = Server::new(root, &data_dir, allow_write)?;
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    loop {
        let input = match read_input_line(&mut reader) {
            Ok(input) => input,
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return Ok(()),
            Err(_) => return Err("Cannot read MCP stdio input.".to_string()),
        };
        let response = match input {
            InputLine::Eof => return Ok(()),
            InputLine::TooLarge => Some(json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": { "code": -32700, "message": "Request exceeds 1 MiB" }
            })),
            InputLine::Line(line) if line.iter().all(u8::is_ascii_whitespace) => continue,
            InputLine::Line(line) => handle_line(&line, &server),
        };
        if let Some(response) = response {
            match write_response(&mut writer, &response) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return Ok(()),
                Err(_) => return Err("Cannot write MCP stdio output.".to_string()),
            }
        }
    }
}

fn configuration() -> Result<(PathBuf, PathBuf, bool), String> {
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    let mut project = None;
    let mut data_dir = None;
    let mut allow_write = false;
    let mut index = 0usize;
    while index < arguments.len() {
        match arguments[index].to_string_lossy().as_ref() {
            "--project" if project.is_none() && index + 1 < arguments.len() => {
                project = Some(PathBuf::from(&arguments[index + 1]));
                index += 2;
            }
            "--data-dir" if data_dir.is_none() && index + 1 < arguments.len() => {
                data_dir = Some(PathBuf::from(&arguments[index + 1]));
                index += 2;
            }
            "--allow-write" if !allow_write => {
                allow_write = true;
                index += 1;
            }
            _ => return Err(usage()),
        }
    }
    let (Some(project), Some(data_dir)) = (project, data_dir) else {
        return Err(usage());
    };
    let root = canonical_directory(&project)?;
    let data_dir = canonical_directory(&data_dir)?;
    Ok((root, data_dir, allow_write))
}

fn usage() -> String {
    "Usage: heron-mcp --project <absolute project directory> --data-dir <absolute data directory> [--allow-write]"
        .to_string()
}

fn canonical_directory(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err("Project and data directories must be absolute paths.".to_string());
    }
    let canonical = path
        .canonicalize()
        .map_err(|_| "Cannot open the project or data directory.".to_string())?;
    if !canonical.is_dir() {
        return Err("Project and data paths must be directories.".to_string());
    }
    Ok(canonical)
}
