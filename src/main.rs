//! `patch` command-line entry point.

fn main() {
    let args = std::env::args_os().map(std::ffi::OsString::into_string);
    let args: Vec<String> = match args.collect() {
        Ok(args) => args,
        Err(arg) => {
            eprintln!("patch: **** argument {} is not valid UTF-8", arg.display());
            std::process::exit(patch::cli::EXIT_TROUBLE);
        }
    };
    match patch::cli::parse(&args) {
        Ok(options) => {
            let status = patch::run::run(&options);
            std::process::exit(status);
        }
        Err(stop) => patch::cli::report(stop),
    }
}
