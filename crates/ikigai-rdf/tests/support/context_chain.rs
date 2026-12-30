// Shared by the context-chain tests of ikigai-rdf, ikigai-html, ikigai-reason and ikigai-sparql
// (each `include!`s it): the JSON-LD bodies whose context terms lead to one another, and the
// child-process harness that runs one door over one body. An abort cannot be caught in the
// process that aborts, so every probe runs in a CHILD (the test binary re-executed with
// `chain_probe_child` named) on a 2 MiB thread, the size of a tokio worker's, and a child that
// dies reads here as a failure with its status.

/// Each way a body may carry a chain of `n` terms past the check.
#[allow(dead_code)]
pub const SHAPES: [&str; 11] = [
    "string",
    "id",
    "type",
    "reverse",
    "scoped",
    "trailing",
    "huge-number",
    "repeated-context",
    "repeated-term",
    "escaped-key",
    "array",
];

/// Further ways one term leads to the next. A link may take two terms here, so these are asked
/// only far past the bound: a name such as `@1`, which is a term and no keyword; `@index`; a
/// term with an empty first prefix; and a prefix before `//` in a term's own name.
#[allow(dead_code)]
pub const LINKS: [&str; 5] = ["at-name", "at-object", "index", "empty-prefix", "slashes"];

/// The terms `t0` … `t{n-1}`, each leading to the next as `shape` says; the last maps to an IRI.
fn chain(shape: &str, n: usize) -> String {
    (0..n)
        .map(|i| {
            let next = i + 1;
            if next == n {
                return format!("\"t{i}\":\"urn:ex:end\"");
            }
            match shape {
                "id" => format!("\"t{i}\":{{\"@id\":\"t{next}:x\"}}"),
                "type" => format!("\"t{i}\":{{\"@id\":\"urn:ex:t{i}\",\"@type\":\"t{next}\"}}"),
                "reverse" => format!("\"t{i}\":{{\"@reverse\":\"t{next}\"}}"),
                "at-name" => format!("\"@{i}\":\"@{next}:x\""),
                "at-object" => format!("\"@{i}\":{{\"@id\":\"@{next}:x\"}}"),
                "index" => format!(
                    "\"t{i}\":{{\"@id\":\"urn:ex:t{i}\",\"@container\":\"@index\",\"@index\":\"t{next}\"}}"
                ),
                "empty-prefix" => format!("\"t{i}\":\":t{next}:x\",\":t{next}:x\":{{}}"),
                "slashes" => format!("\"t{i}\":\"t{next}://x\",\"t{next}://x\":{{}}"),
                _ => format!("\"t{i}\":\"t{next}:x\""),
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// A JSON-LD body of `shape` whose context terms chain `n` deep (for `scoped`, `n` with the
/// scoping term). One triple of data, so a body that is answered has an answer.
#[allow(dead_code)]
pub fn body(shape: &str, n: usize) -> String {
    const DATA: &str = "\"@id\":\"urn:ex:s\",\"urn:ex:p\":\"o\"";
    match shape {
        "string" | "id" | "type" | "reverse" | "at-name" | "at-object" | "index"
        | "empty-prefix" | "slashes" => {
            format!("{{\"@context\":{{{}}},{DATA}}}", chain(shape, n))
        }
        // A term whose scoped context holds the rest of the chain.
        "scoped" => format!(
            "{{\"@context\":{{\"s\":{{\"@id\":\"urn:ex:s\",\"@context\":{{{}}}}}}},{DATA}}}",
            chain("string", n - 1)
        ),
        "trailing" => format!("{{\"@context\":{{{}}},{DATA}}} x", chain("string", n)),
        "huge-number" => format!(
            "{{\"urn:ex:n\":1e999,\"@context\":{{{}}},{DATA}}}",
            chain("string", n)
        ),
        // The chain first, then a harmless context: a reader keeping the last sees only that.
        "repeated-context" => format!(
            "{{\"@context\":{{{}}},\"@context\":{{\"a\":\"urn:ex:a\"}},{DATA}}}",
            chain("string", n)
        ),
        // Every term again, as an IRI: a reader keeping the last definition sees no chain.
        "repeated-term" => {
            let again = (0..n)
                .map(|i| format!("\"t{i}\":\"urn:ex:t{i}\""))
                .collect::<Vec<_>>()
                .join(",");
            format!(
                "{{\"@context\":{{{},{again}}},{DATA}}}",
                chain("string", n)
            )
        }
        "escaped-key" => format!(
            "{{\"\\u0040context\":{{{}}},{DATA}}}",
            chain("string", n)
        ),
        "array" => format!(
            "{{\"@context\":[{{\"a\":\"urn:ex:a\"}},{{{}}}],{DATA}}}",
            chain("string", n)
        ),
        // Wide, not deep: `n` terms, none leading to another.
        "independent" => {
            let terms = (0..n)
                .map(|i| format!("\"t{i}\":\"urn:ex:t{i}\""))
                .collect::<Vec<_>>()
                .join(",");
            format!("{{\"@context\":{{{terms}}},{DATA}}}")
        }
        other => panic!("no shape named {other}"),
    }
}

#[allow(dead_code)]
const CHAIN_PROBE: &str = "IKIGAI_JSONLD_CONTEXT_CHAIN_PROBE";

/// The child's half, called from a `#[test] fn chain_probe_child`: inert unless a parent named
/// a probe (`door:shape:n`). Runs `issue` on a 2 MiB thread, prints the outcome and exits.
#[allow(dead_code)]
pub fn child_main(issue: fn(&str, String) -> Result<String, String>) {
    let Ok(spec) = std::env::var(CHAIN_PROBE) else {
        return;
    };
    let mut parts = spec.split(':');
    let door = parts.next().unwrap().to_string();
    let shape = parts.next().unwrap().to_string();
    let n = parts.next().unwrap().parse::<usize>().unwrap();
    let outcome = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || match issue(&door, body(&shape, n)) {
            Ok(text) => format!("ok {}", text.chars().take(200).collect::<String>()),
            Err(e) => format!("err {e}"),
        })
        .unwrap()
        .join()
        .unwrap();
    println!("\nOUTCOME {}", outcome.replace('\n', " "));
    std::process::exit(0);
}

/// The parent's half: run `door` over `shape` at `n` in a child; what it answered, or a panic
/// naming how it died.
#[allow(dead_code)]
pub fn probe(door: &str, shape: &str, n: usize) -> String {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "chain_probe_child", "--nocapture", "--test-threads=1"])
        .env(CHAIN_PROBE, format!("{door}:{shape}:{n}"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "`{shape}` at {n} through `{door}` did not survive a 2 MiB thread: {} — {}",
        out.status,
        stderr.lines().find(|l| l.contains("overflow")).unwrap_or(&stderr)
    );
    let at = stdout
        .find("\nOUTCOME ")
        .unwrap_or_else(|| panic!("the `{door}` `{shape}` probe reported nothing: {stdout}"));
    stdout[at + "\nOUTCOME ".len()..]
        .lines()
        .next()
        .unwrap_or("")
        .to_string()
}

/// Every shape, 3,000 terms deep, is refused through `door` as an invalid `arg`, and the child
/// lives. 3,000 is well past the bound, 64.
#[allow(dead_code)]
pub fn assert_every_shape_refused(door: &str, arg: &str) {
    for shape in SHAPES.into_iter().chain(LINKS) {
        let outcome = probe(door, shape, 3000);
        assert!(
            outcome.starts_with(&format!("err invalid argument `{arg}`")),
            "`{shape}` through `{door}`: {outcome}"
        );
        // The shapes that are well-formed JSON are refused for their chain.
        if shape != "trailing" {
            assert!(
                outcome.contains("more than 64 deep") && outcome.contains("full IRIs"),
                "`{shape}` through `{door}`: {outcome}"
            );
        }
    }
}
