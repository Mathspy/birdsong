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
const OUTPUT_SECTION_DELIMITED: &str = "---------------OUTPUT-------------------";

/// The orchestrator is an essential piece of running and testing Birdsong applications. The
/// language has no capability of causing any side effects. However, this language isn't purely
/// for embedded applications only. For example you SHOULD be able to build a fully fledged self
/// contained frontend application with Birdsong. But no useful application, including a web
/// application can exist without side effects. Orchestrator are how we solve this inconsistency. A
/// few effects can be handled by each "target" and when those effects are emitted from main() the
/// compiled output wraps main in an orchestrator that knows how to handle those effects.
///
/// Orchestrators are also necessary to communicate between the host language/application and
/// Birdsong. In the case of tests, we use them to get information out of the test as can be seen
/// below
const ECMA_ORCHESTRATOR: &str = "(() => console.log(test()))();";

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
    Success {
        content: String,
        generated: String,
        output: String,
    },
}

impl TestResult {
    fn new(content: &str, result_section: &str) -> Self {
        let generated_and_output = match result_section.split_once(GENERATED_SECTION_DELIMITED) {
            Some(("\n", generated_and_output)) => generated_and_output.trim(),
            _ => todo!(),
        };
        let (generated, output) = match generated_and_output.split_once(OUTPUT_SECTION_DELIMITED) {
            Some((generated, output)) => (generated.trim(), output.trim()),
            _ => todo!(),
        };

        TestResult::Success {
            content: content.to_owned(),
            generated: generated.to_owned(),
            output: output.to_owned(),
        }
    }

    fn save<P>(&self, path: P)
    where
        P: AsRef<Path>,
    {
        let TestResult::Success {
            content,
            generated,
            output,
        } = self;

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
{}
{}
",
                content.trim(),
                RESULTS_SECTION_DELIMITER,
                GENERATED_SECTION_DELIMITED,
                generated.trim(),
                OUTPUT_SECTION_DELIMITED,
                output.trim(),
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
            TestResult::Success {
                content,
                generated,
                output,
            } => {
                write!(
                    f,
                    "{}

{}:

{}

{}:

{}

Accept? (y/n)",
                    terminal::indented(content),
                    terminal::underline("Generated"),
                    terminal::indented(generated),
                    terminal::underline("Output"),
                    terminal::indented(output),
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

    let compiler_output = birdsong_compiler.wait_with_output().expect("TODO").stdout;

    let mut run_test = Command::new("deno")
        .arg("run")
        .arg("-")
        .stdout(Stdio::piped())
        .stdin(Stdio::piped())
        .spawn()
        .expect("TODO");

    let mut stdin = run_test.stdin.take().unwrap();
    thread::scope({
        let compiler_output = compiler_output.as_slice();
        move |scope| {
            scope.spawn(move || {
                stdin
                    .write_all(compiler_output)
                    .expect("Failed to write to stdin");

                stdin
                    .write_all(ECMA_ORCHESTRATOR.as_bytes())
                    .expect("Failed to write to stdin");
            });
        }
    });

    let run_output = run_test.wait_with_output().expect("Failed to read stdout");
    let mut run_output =
        String::from_utf8(run_output.stdout).expect("birdsong stdout invalid utf8");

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
            stdin
                .write_all(&compiler_output)
                .expect("Failed to write to stdin");
        });
    });

    let format_output = deno_fmt.wait_with_output().expect("Failed to read stdout");
    let mut format_output =
        String::from_utf8(format_output.stdout).expect("birdsong stdout invalid utf8");

    // trimming in place to save an allocation
    format_output.truncate(format_output.trim_end().len());
    run_output.truncate(run_output.trim_end().len());

    TestResult::Success {
        content: test_content.to_owned(),
        generated: format_output,
        output: run_output,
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
