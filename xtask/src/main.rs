mod terminal;

use std::{
    env, fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
};

const RESULTS_SECTION_DELIMITER: &str = "----------------------------------------";
const GENERATED_SECTION_DELIMITED: &str = "---------------GENERATED----------------";

fn dir_from_root<P>(dir: P) -> PathBuf
where
    P: AsRef<Path>,
{
    env::var("CARGO_MANIFEST_DIR")
        .ok()
        .as_ref()
        .map(Path::new)
        .and_then(|path| path.parent()?.join(dir).canonicalize().ok())
        .expect("CARGO_MANIFEST_DIR env var is not what it was expected to be")
}

#[derive(Debug, PartialEq, Eq)]
enum TestResult {
    Success { content: String, generated: String },
}

impl TestResult {
    fn new(content: &str, result_section: &str) -> Self {
        let generated = match result_section.split_once(GENERATED_SECTION_DELIMITED) {
            Some(("\n", generated)) => generated.trim(),
            _ => todo!(),
        };

        TestResult::Success {
            content: content.to_owned(),
            generated: generated.to_owned(),
        }
    }

    fn save<P>(&self, path: P)
    where
        P: AsRef<Path>,
    {
        let TestResult::Success { content, generated } = self;

        let mut file = fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(path)
            .expect("TODO");

        file.write_all(
            format!(
                "{}
{}
{}
{}
{}
",
                content.trim(),
                RESULTS_SECTION_DELIMITER,
                GENERATED_SECTION_DELIMITED,
                generated.trim(),
                RESULTS_SECTION_DELIMITER
            )
            .as_bytes(),
        )
        .expect("TODO");
    }
}

impl fmt::Display for TestResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TestResult::Success { content, generated } => {
                write!(
                    f,
                    "{}

{}:

{}

Accept? (y/n)",
                    terminal::indented(content),
                    terminal::underline("Generated"),
                    terminal::indented(generated),
                )
            }
        }
    }
}

// TODO: Better error handling
fn run_test(test_content: &str) -> TestResult {
    let target = dir_from_root("target").join("debug/birdsong");

    let mut birdsong_compiler = Command::new(target)
        .stdout(Stdio::piped())
        .stdin(Stdio::piped())
        .spawn()
        .expect("failed to spawn child");

    let mut stdin = birdsong_compiler.stdin.take().unwrap();
    thread::scope(move |scope| {
        scope.spawn(move || {
            stdin
                .write_all(test_content.as_bytes())
                .expect("Failed to write to stdin");
        });
    });

    let output = birdsong_compiler.wait_with_output().expect("TODO").stdout;

    let mut deno_fmt = Command::new("deno")
        .arg("fmt")
        .arg("-")
        .stdout(Stdio::piped())
        .stdin(Stdio::piped())
        .spawn()
        .expect("TODO");

    let mut stdin = deno_fmt.stdin.take().unwrap();
    thread::scope(move |scope| {
        scope.spawn(move || {
            stdin.write_all(&output).expect("Failed to write to stdin");
        });
    });

    let output = deno_fmt.wait_with_output().expect("Failed to read stdout");
    let mut output = String::from_utf8(output.stdout).expect("birdsong stdout invalid utf8");

    // trimming in place to save an allocation
    output.truncate(output.trim_end().len());

    TestResult::Success {
        content: test_content.to_owned(),
        generated: output,
    }
}

enum RunResult {
    Untested(TestResult),
    Passing,
}

fn test_file(test_content: &str) -> RunResult {
    let (test_content, results_section) = match test_content.split_once(RESULTS_SECTION_DELIMITER) {
        Some(split) => split,
        None => return RunResult::Untested(run_test(test_content)),
    };

    let results_section = match results_section.split_once(RESULTS_SECTION_DELIMITER) {
        Some((results_section, "\n")) => results_section,
        Some(_) => todo!(),
        None => todo!(),
    };

    let old_result = TestResult::new(test_content, results_section);
    let new_result = run_test(test_content);

    if new_result == old_result {
        return RunResult::Passing;
    }

    todo!();
}

fn run_tests() {
    let tests_dir = dir_from_root("tests");

    let tests = fs::read_dir(&tests_dir)
        .expect("couldn't locate tests directory")
        .map(|test| Ok::<_, io::Error>(tests_dir.join(test?.path())))
        .collect::<Result<Vec<_>, _>>()
        .expect("failed to read test path");

    let (sender, receiver) = mpsc::channel();

    thread::scope(move |scope| {
        scope.spawn(move || result_thread(receiver));

        for test in tests {
            scope.spawn({
                let sender = sender.clone();
                move || {
                    let test_content = fs::read_to_string(&test).expect("TODO");

                    let result = test_file(&test_content);

                    sender.send((test, result)).expect("TODO");
                }
            });
        }
    });
}

fn result_thread(receiver: mpsc::Receiver<(PathBuf, RunResult)>) {
    let (stdin_sender, stdin_receiver) = mpsc::channel();
    thread::spawn(move || {
        let stdin = io::stdin();

        let mut buf = String::with_capacity(16);

        while stdin.read_line(&mut buf).is_ok() {
            let Ok(_) = stdin_sender.send(match buf.as_str().trim() {
                "y" | "Y" => true,
                "n" | "N" => false,
                _ => todo!(),
            }) else {
                // The receiver end closed, we can shut down the thread now
                break;
            };
        }
    });

    #[derive(Default)]
    struct Results {
        updated: usize,
        passing: usize,
    }

    let mut results = Results::default();

    for (test, result) in receiver {
        match result {
            RunResult::Untested(test_result) => {
                terminal::clear_and_reset_cursor();

                println!("{}:\n", terminal::underline("New test"));
                print!("{test_result}");
                io::stdout().flush().unwrap();

                let accepted = loop {
                    match stdin_receiver.try_recv() {
                        Ok(accepted) => break accepted,
                        Err(mpsc::TryRecvError::Empty) => continue,
                        Err(mpsc::TryRecvError::Disconnected) => todo!(),
                    }
                };

                if !accepted {
                    todo!();
                }

                test_result.save(test);

                results.updated += 1;
                results.passing += 1;
            }
            RunResult::Passing => {
                results.passing += 1;
            }
        }
    }

    terminal::clear_and_reset_cursor();
    println!(
        "Summary:
    
Passing: {} (updated: {}) [100%]",
        results.passing, results.updated
    )
}

fn main() {
    let command = env::args().nth(1);

    match command.as_deref() {
        Some("test") => run_tests(),
        Some(other) => eprintln!("Unknown command: {other}"),
        None => eprintln!("Must provide command"),
    }
}
