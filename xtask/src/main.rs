mod terminal;

use std::{
    env, fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    sync::mpsc,
    thread,
    time::Instant,
};

const RESULTS_SECTION_DELIMITER: &str = "----------------------------------------";
const GENERATED_SECTION_DELIMITED: &str = "---------------GENERATED----------------";
const OUTPUT_SECTION_DELIMITED: &str = "---------------OUTPUT-------------------";
const EFFECT_SECTION_DELIMITED: &str = "---------------EFFECTS------------------";
const ERRORS_SECTION_DELIMITED: &str = "---------------ERRORS-------------------";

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
const ECMA_ORCHESTRATOR: &str = r#"
(() => {
    // PCG random number generator based on the one described on Wikipedia here:
    // https://en.wikipedia.org/wiki/Permuted_congruential_generator
    function rotr32(x, r) {
        return (x >> r) | BigInt.asUintN(32, x << ((~r + 1n) & 31n));
    }

    const MULTI = 6364136223846793005n;
    const INC = 1442695040888963407n;

    function rand() {
        let state = 0x4d595df4d0f33173n;

        let self = {
            gen_u32() {
                let x = state;
                let count = x >> 59n;
                state = BigInt.asUintN(64, x * MULTI + INC);
                x ^= x >> 18n;
                return Number(rotr32(BigInt.asUintN(32, x >> 27n), count));
            },
            gen_int_max(max) {
                let percentage = self.gen_u32() / 4294967295;
                return Math.floor(percentage * max);
            },
        };

        return self;
    }

    // Simple logger for stderr
    function logToStderr(output) {
        const encoder = new TextEncoder();
        const data = encoder.encode(output);
        Deno.stderr.writeSync(data);
    }

    // Effect handler for tests. Handles all effects we expect to encounter in tests
    function test_handler(gen) {
        let { value, done } = gen.next();

        // Here lives the handler's state
        let rng = rand();

        while (!done) {
            if (value.eff === 0x76efbbb3) { // Console
                logToStderr(`log(${JSON.stringify(value.arg1)})\n`);

                ({ value, done } = gen.next(null));
            } else if (value.eff === 0xe6056d2e) { // Random
                let num = rng.gen_int_max(100);

                logToStderr(`rng() = ${num}\n`);

                ({ value, done } = gen.next(num));
            } else {
                throw Error("unexpected effect " + value.eff);
            }
        }

        return value;
    }

    let output = test();

    // TODO:
    // This next section is a hack until we emit information about what kind of program we
    // generated _somewhere_
    if (output instanceof Iterator && typeof output[Symbol.iterator] === "function") {
        output = test_handler(output);
    }
    // end hack

    console.log(JSON.stringify(output));
})();"#;

fn panic_with_path<P: AsRef<Path>>(
    cause: &'static str,
    path: P,
    root: &dyn std::error::Error,
) -> ! {
    panic!(
        "{cause} file {path}\nCaused by: {root}",
        path = path.as_ref().display()
    )
}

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
        effects: Option<String>,
    },
    Fail {
        content: String,
        errors: String,
    },
}

struct InvalidTest;

impl TestResult {
    fn new(content: &str, result_section: &str) -> Result<Self, InvalidTest> {
        let all_sections = match result_section.split_once(GENERATED_SECTION_DELIMITED) {
            Some(("\n", all_sections)) => all_sections.trim(),
            _ => match result_section.split_once(ERRORS_SECTION_DELIMITED) {
                Some(("\n", errors)) => {
                    return Ok(TestResult::Fail {
                        content: content.to_owned(),
                        errors: errors.trim_matches('\n').to_owned(),
                    });
                }
                _ => return Err(InvalidTest),
            },
        };
        let (generated, output_and_maybe_effects) =
            match all_sections.split_once(OUTPUT_SECTION_DELIMITED) {
                Some((generated, output_and_maybe_effects)) => {
                    (generated.trim(), output_and_maybe_effects)
                }
                _ => return Err(InvalidTest),
            };
        let (output, effects) = match output_and_maybe_effects.split_once(EFFECT_SECTION_DELIMITED)
        {
            Some((output, effects)) => (output.trim(), Some(effects.trim().to_owned())),
            _ => (output_and_maybe_effects.trim(), None),
        };

        Ok(TestResult::Success {
            content: content.to_owned(),
            generated: generated.to_owned(),
            output: output.to_owned(),
            effects,
        })
    }

    fn as_snapshot(&self) -> String {
        match self {
            TestResult::Success {
                content,
                generated,
                output,
                effects,
            } => {
                use std::fmt::Write;

                let mut snapshot = String::new();

                let _ = write!(
                    &mut snapshot,
                    "{}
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
                );

                if let Some(effects) = effects {
                    let _ = write!(
                        &mut snapshot,
                        "{}
{}
",
                        EFFECT_SECTION_DELIMITED, effects
                    );
                }

                let _ = writeln!(&mut snapshot, "{}", RESULTS_SECTION_DELIMITER);

                snapshot
            }
            TestResult::Fail { content, errors } => format!(
                "{}
{}
{}
{}
{}
",
                content.trim(),
                RESULTS_SECTION_DELIMITER,
                ERRORS_SECTION_DELIMITED,
                errors.trim_matches('\n'),
                RESULTS_SECTION_DELIMITER
            ),
        }
    }

    /// This function will panic if it can't save because if that happens then the user is very
    /// likely running us without enough permissions which isn't worth explaining in the output test
    /// summary individually.
    fn save<P>(&self, path: P)
    where
        P: AsRef<Path>,
    {
        let snapshot = self.as_snapshot();

        let mut file = fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(&path)
            .unwrap_or_else(|err| panic_with_path("couldn't open", &path, &err));

        file.write_all(snapshot.as_bytes())
            .unwrap_or_else(|err| panic_with_path("couldn't write", &path, &err));
    }
}

impl fmt::Display for TestResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TestResult::Success {
                content,
                generated,
                output,
                effects,
            } => {
                write!(
                    f,
                    "{}

{}:

{}

{}:

{}",
                    terminal::indented(content),
                    terminal::underline("Generated"),
                    terminal::indented(generated),
                    terminal::underline("Output"),
                    terminal::indented(output),
                )?;

                if let Some(effects) = effects {
                    write!(
                        f,
                        "{}:

{}",
                        terminal::underline("Effects"),
                        terminal::indented(effects)
                    )?;
                }

                Ok(())
            }
            TestResult::Fail { content, errors } => {
                write!(
                    f,
                    "{}

{}:

{}",
                    terminal::indented(content),
                    terminal::underline("Errors"),
                    terminal::indented(errors),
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
        .stderr(Stdio::piped())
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

    let compiler_output = birdsong_compiler.wait_with_output().expect("TODO");

    if !compiler_output.status.success() {
        let errors = str::from_utf8(&compiler_output.stderr).expect("TODO");

        return TestResult::Fail {
            content: test_content.to_owned(),
            errors: errors.trim_matches('\n').to_owned(),
        };
    }

    let compiler_output = compiler_output.stdout;

    let mut run_test = Command::new("deno")
        .arg("run")
        .arg("-")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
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
    if !run_output.status.success() {
        let errors = str::from_utf8(&run_output.stderr).expect("TODO");

        return TestResult::Fail {
            content: test_content.to_owned(),
            errors: errors.trim_matches('\n').to_owned(),
        };
    }
    let mut effect_output =
        String::from_utf8(run_output.stderr).expect("birdsong stderr invalid utf8");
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
    effect_output.truncate(effect_output.trim_end().len());

    TestResult::Success {
        content: test_content.to_owned(),
        generated: format_output,
        output: run_output,
        effects: if effect_output.is_empty() {
            None
        } else {
            Some(effect_output)
        },
    }
}

#[derive(Debug)]
enum RunResult {
    Untested(TestResult),
    Changed {
        old: TestResult,
        new: TestResult,
    },
    Passing,
    /// The test file itself couldn't be parsed
    InvalidTest,
}

fn test_file(test_content: &str) -> RunResult {
    let (test_content, results_section) = match test_content.split_once(RESULTS_SECTION_DELIMITER) {
        Some(split) => split,
        None => return RunResult::Untested(run_test(test_content)),
    };

    let results_section = match results_section.split_once(RESULTS_SECTION_DELIMITER) {
        Some((results_section, "\n")) => results_section,
        _ => return RunResult::InvalidTest,
    };

    let old_result = match TestResult::new(test_content, results_section) {
        Ok(old_result) => old_result,
        Err(InvalidTest) => return RunResult::InvalidTest,
    };
    let new_result = run_test(test_content);

    if new_result == old_result {
        return RunResult::Passing;
    }

    RunResult::Changed {
        old: old_result,
        new: new_result,
    }
}

fn run_tests(subcommand: Option<String>) -> ExitCode {
    let test_runner_start_time = Instant::now();
    let tests_dir = dir_from_root("tests");

    let tests = fs::read_dir(&tests_dir)
        .expect("couldn't locate tests directory")
        .map(|test| Ok::<_, io::Error>(tests_dir.join(test?.path())))
        .filter(|test_path| match (&subcommand, test_path) {
            (None, _) | (_, Err(_)) => true,
            (Some(test_filter), Ok(path)) => path
                .file_name()
                .and_then(|file_name| file_name.to_str())
                .map(|file_name| file_name.contains(test_filter))
                .unwrap_or(true),
        })
        .collect::<Result<Vec<_>, _>>()
        .expect("failed to read test path");

    let (sender, receiver) = mpsc::channel();

    let total_test_count = tests.len();

    let results = thread::scope(move |scope| {
        let results = scope.spawn(move || result_thread(tests_dir, receiver));

        // This is a way for us to move the sender into the thread and still have directly access to
        // it. Without this line below we wouldn't be able to drop it as it would be stored on the
        // callback object no direct access.
        let sender = sender;
        for test in tests {
            let sender = sender.clone();

            scope.spawn(move || {
                let test_content = fs::read_to_string(&test).expect("TODO");

                let result = test_file(&test_content);

                sender.send((test, result)).expect("TODO");
            });
        }

        // We have to drop sender here otherwise the results thread will never be notified that the
        // last sender was shutdown
        drop(sender);

        results.join()
    })
    .expect("TODO");

    if results.total() != total_test_count {
        // If any of the test threads panic, the above scoped thread spawner would also panic
        // because we don't join on any of those threads, this is fine for now, those threads should
        // NOT panic and if they are then we really should be fixing them
        unreachable!(
            "One of the test threads panicked. Test threads should never panic.

            Why did it panic? Let's handle that and if we can't we have to implement this"
        );
    }

    let test_run_time = test_runner_start_time.elapsed();

    terminal::clear_and_reset_cursor();
    println!("{results}\n\nin {:.3}s", test_run_time.as_secs_f32());

    if results.has_errors() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[derive(Default)]
#[must_use]
struct ResultsSummary {
    passing: usize,
    failing: usize,
    invalid: Vec<PathBuf>,

    /// Sub-count of new that represents a new test output the user accepted
    new: usize,
    /// Sub-count of passing that represents an update the user accepted
    updated: usize,
}

impl ResultsSummary {
    fn has_errors(&self) -> bool {
        self.failing + self.invalid.len() > 0
    }

    fn total(&self) -> usize {
        self.passing + self.failing + self.invalid.len()
    }

    fn percentage_passing(&self) -> f64 {
        ((self.passing as f64) / (self.total() as f64)) * 100.0
    }

    fn percentage_failing(&self) -> f64 {
        ((self.failing as f64) / (self.total() as f64)) * 100.0
    }

    fn percentage_invalid(&self) -> f64 {
        ((self.invalid.len() as f64) / (self.total() as f64)) * 100.0
    }
}

impl fmt::Display for ResultsSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Summary:

    Passing: {}/{}",
            self.passing,
            self.total(),
        )?;
        if self.new > 0 {
            write!(f, " (new: {})", self.new)?;
        }
        if self.updated > 0 {
            write!(f, " (updated: {})", self.updated)?;
        }
        write!(f, " [{:.2}%]", self.percentage_passing())?;

        write!(
            f,
            "
    Failing: {}/{} [{:.2}%]",
            self.failing,
            self.total(),
            self.percentage_failing()
        )?;

        if !self.invalid.is_empty() {
            write!(
                f,
                "
    Invalid tests: {}/{} [{:.2}%]",
                self.invalid.len(),
                self.total(),
                self.percentage_invalid()
            )?;

            self.invalid.iter().try_for_each(|path| {
                write!(
                    f,
                    "
        - {}",
                    path.display()
                )
            })?;
        }

        Ok(())
    }
}

fn result_thread(dir: PathBuf, receiver: mpsc::Receiver<(PathBuf, RunResult)>) -> ResultsSummary {
    let (stdin_sender, stdin_receiver) = mpsc::channel();
    thread::spawn(move || {
        let stdin = io::stdin();

        let mut buf = String::with_capacity(16);

        while stdin.read_line(&mut buf).is_ok() {
            let Ok(_) = stdin_sender.send(buf.trim().to_string()) else {
                // The receiver end closed, we can shut down the thread now
                break;
            };

            buf.clear();
        }
    });

    let mut results = ResultsSummary::default();

    for (test, result) in receiver {
        let (result_to_save_on_accept, first_time_running_test) = match result {
            RunResult::Untested(test_result) => {
                terminal::clear_and_reset_cursor();

                println!(
                    "{}: {}\n",
                    terminal::underline("New test"),
                    test.strip_prefix(&dir).unwrap().display()
                );
                println!("{test_result}");

                (test_result, true)
            }
            RunResult::Changed { old, new } => {
                terminal::clear_and_reset_cursor();

                println!(
                    "{}: {}\n{}:",
                    terminal::underline("Changed test result"),
                    test.strip_prefix(&dir).unwrap().display(),
                    terminal::underline("Old")
                );
                println!("{old}\n");
                println!("{}:", terminal::underline("New"));
                println!("{new}");

                (new, false)
            }
            RunResult::Passing => {
                results.passing += 1;

                continue;
            }
            RunResult::InvalidTest => {
                results
                    .invalid
                    .push(test.strip_prefix(&dir).unwrap().to_path_buf());

                continue;
            }
        };

        // Loop until the user provides us a valid answer for the prompt
        loop {
            print!("Accept? (y/n) ");
            io::stdout().flush().unwrap();

            let user_input = match stdin_receiver.recv() {
                Ok(accepted) => accepted,
                Err(mpsc::RecvError) => todo!(),
            };

            match user_input.as_str() {
                // Save snapshot
                "y" | "Y" => {
                    result_to_save_on_accept.save(test);

                    if first_time_running_test {
                        results.new += 1;
                    } else {
                        results.updated += 1;
                    }
                    results.passing += 1;

                    break;
                }
                // Consider test to be failed since the change wasn't accepted
                "n" | "N" => {
                    results.failing += 1;

                    break;
                }
                unknown => println!("Unknown command '{unknown}'"),
            }
        }
    }

    results
}

fn main() -> ExitCode {
    let mut args = env::args();
    let command = args.nth(1);

    match command.as_deref() {
        Some("test") => {
            let subcommand = args.next();
            run_tests(subcommand)
        }
        Some(other) => {
            eprintln!("Unknown command: {other}");
            ExitCode::FAILURE
        }
        None => {
            eprintln!("Must provide command");
            ExitCode::FAILURE
        }
    }
}
