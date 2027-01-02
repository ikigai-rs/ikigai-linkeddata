#![cfg(all(feature = "jelly", feature = "transrept"))]

use futures::executor::block_on;
use ikigai_core::{
    ArgRef, Body, Capability, Description, Endpoint, Exact, Invocation, Iri, Kernel, ReprType,
    Representation, Request, Verb,
};
use ikigai_rdf::jelly::{decode_jelly, JellyLimits, Physical};
use std::sync::Arc;

const TTL: &str = "<urn:s> <urn:p> <urn:o> .\n";
const NQ: &str = "<urn:s> <urn:p> <urn:o> <urn:g> .\n";
const MEDIA: &str = "application/x-jelly-rdf";

fn request(args: &[(&str, &[u8])]) -> Request {
    args.iter().fold(
        Request::new(Verb::Source, Iri::parse("urn:rdf:transrept").unwrap()),
        |r, (name, value)| r.with_arg(*name, ArgRef::Inline(value.to_vec())),
    )
}

fn issue(kernel: &Kernel, args: &[(&str, &[u8])]) -> ikigai_core::Result<Representation> {
    block_on(kernel.issue(request(args), &Capability::root()))
}

#[test]
fn default_space_does_not_advertise_jelly_but_opt_in_does() {
    let default = Kernel::new(Arc::new(ikigai_rdf::space()));
    let enabled = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly()));
    assert!(default.select_transreptor("text/turtle", MEDIA).is_none());
    assert!(default.select_transreptor(MEDIA, "text/turtle").is_none());
    for (source, endpoint, document, physical) in [
        ("text/turtle", "urn:rdf:jelly-graph", TTL, Physical::Triples),
        (
            "application/n-quads",
            "urn:rdf:jelly-dataset",
            NQ,
            Physical::Quads,
        ),
    ] {
        let plan = enabled.select_transreptor(source, MEDIA).unwrap();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].endpoint, endpoint);
        let req = Request::new(Verb::Source, Iri::parse(endpoint).unwrap())
            .with_arg("content", ArgRef::Inline(document.as_bytes().to_vec()))
            .with_arg("as", ArgRef::Inline(MEDIA.as_bytes().to_vec()));
        let binary = block_on(enabled.issue(req, &Capability::root())).unwrap();
        assert_eq!(
            decode_jelly(&binary.bytes, JellyLimits::default(), "content")
                .unwrap()
                .physical,
            Some(physical)
        );
    }
    let plan = enabled.select_transreptor(MEDIA, "text/turtle").unwrap();
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].endpoint, "urn:rdf:jelly-decoder");
    let encoded = issue(
        &enabled,
        &[("content", TTL.as_bytes()), ("as", MEDIA.as_bytes())],
    )
    .unwrap();
    let req = Request::new(Verb::Source, Iri::parse(&plan[0].endpoint).unwrap())
        .with_arg("content", ArgRef::Inline(encoded.bytes))
        .with_arg("as", ArgRef::Inline(b"text/turtle".to_vec()));
    let decoded = block_on(enabled.issue(req, &Capability::root())).unwrap();
    assert!(String::from_utf8(decoded.bytes)
        .unwrap()
        .contains("<urn:s>"));
    assert!(enabled
        .select_transreptor("application/rdf+xml", "text/html")
        .is_some());
    for endpoint in [
        "urn:rdf:transrept",
        "urn:rdf:jelly-graph",
        "urn:rdf:jelly-dataset",
        "urn:rdf:jelly-decoder",
    ] {
        let description = enabled.describe_pattern(endpoint).unwrap();
        let mut expected = description.transreption().unwrap().to.clone();
        if endpoint == "urn:rdf:transrept" {
            // Automatic Jelly conversion uses the dedicated, format-specific routes.
            expected.push(MEDIA.into());
        }
        assert_eq!(description.outputs, expected, "{endpoint}");
    }
}

#[test]
fn turtle_and_nquads_round_trip() {
    let kernel = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly()));
    for (input, source, target, physical) in [
        (TTL, "text/turtle", "text/turtle", Physical::Triples),
        (
            NQ,
            "application/n-quads",
            "application/n-quads",
            Physical::Quads,
        ),
    ] {
        let binary = issue(
            &kernel,
            &[
                ("content", input.as_bytes()),
                ("from", source.as_bytes()),
                ("as", MEDIA.as_bytes()),
            ],
        )
        .unwrap();
        assert_eq!(binary.repr_type.media_type, MEDIA);
        let decoded = decode_jelly(&binary.bytes, JellyLimits::default(), "content").unwrap();
        assert_eq!(decoded.physical, Some(physical));
        let back = issue(
            &kernel,
            &[
                ("content", &binary.bytes),
                ("from", MEDIA.as_bytes()),
                ("as", target.as_bytes()),
            ],
        )
        .unwrap();
        let format = oxrdfio::RdfFormat::from_media_type(target).unwrap();
        let quads = oxrdfio::RdfParser::from_format(format)
            .for_slice(&back.bytes)
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(quads, decoded.quads);
        if source == "application/n-quads" {
            let error = issue(
                &kernel,
                &[
                    ("content", &binary.bytes),
                    ("from", MEDIA.as_bytes()),
                    ("as", b"text/turtle"),
                ],
            )
            .unwrap_err()
            .to_string();
            assert!(
                error.contains("named graphs") && error.contains("application/trig"),
                "{error}"
            );
        }
    }
}

struct Source {
    media: &'static str,
    bytes: Vec<u8>,
}
#[async_trait::async_trait]
impl Endpoint for Source {
    async fn invoke(&self, _: &Invocation<'_>) -> ikigai_core::Result<Representation> {
        Ok(Representation::new(ReprType::new(self.media), self.bytes.clone()).cacheable())
    }
    async fn invoke_body(&self, _: &Invocation<'_>) -> ikigai_core::Result<Representation<Body>> {
        Ok(
            Representation::from_body(ReprType::new(self.media), Body::from(self.bytes.clone()))
                .cacheable(),
        )
    }
    fn describe(&self) -> Description {
        Description::new("source").verb(Verb::Source)
    }
}

#[test]
fn source_media_identifies_jelly_and_relative_iris_use_the_source_base() {
    let seed = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly()));
    let binary = issue(
        &seed,
        &[("content", TTL.as_bytes()), ("as", MEDIA.as_bytes())],
    )
    .unwrap()
    .bytes;
    let space = ikigai_rdf::space_with_jelly()
        .bind(
            Exact::new("urn:test:jelly"),
            Source {
                media: MEDIA,
                bytes: binary,
            },
        )
        .bind(
            Exact::new("urn:http:get"),
            Source {
                media: "text/turtle",
                bytes: b"<s> <p> <o> .".to_vec(),
            },
        );
    let kernel = Kernel::new(Arc::new(space));
    let text = issue(
        &kernel,
        &[("src", b"urn:test:jelly"), ("as", b"application/n-quads")],
    )
    .unwrap();
    assert!(String::from_utf8(text.bytes).unwrap().contains("<urn:s>"));
    let relative = issue(
        &kernel,
        &[
            ("src", b"http://example.test/base"),
            ("as", MEDIA.as_bytes()),
        ],
    )
    .unwrap();
    let decoded = decode_jelly(&relative.bytes, JellyLimits::default(), "content").unwrap();
    assert_eq!(
        decoded.quads[0].subject.to_string(),
        "<http://example.test/s>"
    );
}

struct Live;
#[async_trait::async_trait]
impl Endpoint for Live {
    async fn invoke(&self, _: &Invocation<'_>) -> ikigai_core::Result<Representation> {
        Ok(Representation::new(
            ReprType::new("text/turtle"),
            TTL.as_bytes().to_vec(),
        ))
    }
    async fn invoke_body(&self, _: &Invocation<'_>) -> ikigai_core::Result<Representation<Body>> {
        let chunks =
            futures::stream::iter(vec![Ok(ikigai_core::Bytes::from_static(TTL.as_bytes()))]);
        Ok(Representation::from_body(
            ReprType::new("text/turtle"),
            Body::once(chunks),
        ))
    }
    fn describe(&self) -> Description {
        Description::new("live").verb(Verb::Source)
    }
}

#[test]
fn stable_sources_are_replayable_and_live_sources_are_one_shot() {
    let space = ikigai_rdf::space_with_jelly()
        .bind(
            Exact::new("urn:test:stored"),
            Source {
                media: "text/turtle",
                bytes: TTL.as_bytes().to_vec(),
            },
        )
        .bind(Exact::new("urn:test:live"), Live);
    let kernel = Kernel::new(Arc::new(space));
    for (src, replayable) in [("urn:test:stored", true), ("urn:test:live", false)] {
        let result = block_on(kernel.issue_body(
            request(&[("src", src.as_bytes()), ("as", MEDIA.as_bytes())]),
            &Capability::root(),
        ))
        .unwrap();
        assert_eq!(matches!(result.bytes, Body::Replay(_)), replayable, "{src}");
        assert_eq!(matches!(result.bytes, Body::Once(_)), !replayable, "{src}");
        let bytes = block_on(result.bytes.collect(100_000)).unwrap();
        assert_eq!(
            decode_jelly(&bytes, JellyLimits::default(), "content")
                .unwrap()
                .quads
                .len(),
            1
        );
    }
}

#[test]
fn a_large_export_names_the_default_limit_and_a_host_can_raise_it() {
    use futures::TryStreamExt;
    let document = TTL.repeat(300_000);
    let default = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly()));
    let binary = issue(
        &default,
        &[("content", document.as_bytes()), ("as", MEDIA.as_bytes())],
    )
    .unwrap()
    .bytes;
    let read = |kernel: &Kernel| {
        let answer = block_on(kernel.issue_body(
            request(&[
                ("content", &binary),
                ("from", MEDIA.as_bytes()),
                ("as", b"application/n-quads"),
            ]),
            &Capability::root(),
        ))
        .unwrap();
        block_on(
            answer
                .bytes
                .into_stream()
                .try_fold(0usize, |total, bytes| async move {
                    Ok(total + bytes.iter().filter(|&&b| b == b'\n').count())
                }),
        )
    };
    let error = read(&default).unwrap_err().to_string();
    assert!(error.contains("JellyLimits::parsed_bytes"), "{error}");
    let limits = JellyLimits::default()
        .with_parsed_bytes(128 << 20)
        .with_nodes(2_000_000);
    let larger = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly_limits(limits)));
    assert_eq!(read(&larger).unwrap(), 300_000);
}

#[test]
fn blank_node_identity_survives_a_dataset_round_trip() {
    let input = "_:same <urn:p> _:other <urn:g> .\n_:other <urn:q> _:same <urn:g> .\n";
    let kernel = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly()));
    let binary = issue(
        &kernel,
        &[
            ("content", input.as_bytes()),
            ("from", b"application/n-quads"),
            ("as", MEDIA.as_bytes()),
        ],
    )
    .unwrap();
    let back = issue(
        &kernel,
        &[
            ("content", &binary.bytes),
            ("from", MEDIA.as_bytes()),
            ("as", b"application/n-quads"),
        ],
    )
    .unwrap();
    let quads = oxrdfio::RdfParser::from_format(oxrdfio::RdfFormat::NQuads)
        .for_slice(&back.bytes)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(quads.len(), 2);
    assert_eq!(quads[0].subject.to_string(), quads[1].object.to_string());
    assert_eq!(quads[0].object.to_string(), quads[1].subject.to_string());
    assert_eq!(quads[0].graph_name.to_string(), "<urn:g>");
}

#[cfg(feature = "rdf-12")]
#[test]
fn a_triple_term_survives_without_becoming_an_asserted_statement() {
    let input = "<urn:s> <urn:p> <<( <urn:a> <urn:q> <urn:b> )>> .\n";
    let kernel = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly()));
    let binary = issue(
        &kernel,
        &[
            ("content", input.as_bytes()),
            ("from", b"text/turtle"),
            ("as", MEDIA.as_bytes()),
        ],
    )
    .unwrap();
    let decoded = decode_jelly(&binary.bytes, JellyLimits::default(), "content").unwrap();
    assert_eq!(decoded.quads.len(), 1);
    let back = issue(
        &kernel,
        &[
            ("content", &binary.bytes),
            ("from", MEDIA.as_bytes()),
            ("as", b"text/turtle"),
        ],
    )
    .unwrap();
    let quads = oxrdfio::RdfParser::from_format(oxrdfio::RdfFormat::Turtle)
        .for_slice(&back.bytes)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(quads, decoded.quads);
}

struct Planned(Vec<u8>);
#[async_trait::async_trait]
impl Endpoint for Planned {
    async fn invoke(&self, inv: &Invocation<'_>) -> ikigai_core::Result<Representation> {
        self.invoke_body(inv).await?.collect(100_000).await
    }
    async fn invoke_body(&self, inv: &Invocation<'_>) -> ikigai_core::Result<Representation<Body>> {
        let plan = inv.select_transreptor(MEDIA, "text/turtle").unwrap();
        let input = Representation::from_body(ReprType::new(MEDIA), Body::from(self.0.clone()));
        inv.transrept(input, &plan).await
    }
}

#[test]
fn core_plan_passes_binary_content_to_the_selected_decoder() {
    let seed = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly()));
    let binary = issue(
        &seed,
        &[("content", TTL.as_bytes()), ("as", MEDIA.as_bytes())],
    )
    .unwrap()
    .bytes;
    let kernel = Kernel::new(Arc::new(
        ikigai_rdf::space_with_jelly().bind(Exact::new("urn:test:plan"), Planned(binary)),
    ));
    let req = Request::new(Verb::Source, Iri::parse("urn:test:plan").unwrap());
    let out = block_on(kernel.issue(req, &Capability::root())).unwrap();
    assert!(String::from_utf8(out.bytes).unwrap().contains("<urn:s>"));
}

#[test]
fn host_limits_distinct_blank_node_labels() {
    let limits = JellyLimits::default().with_blank_node_bytes(4096);
    let kernel = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly_limits(limits)));
    let encode = |text: &str| {
        issue(
            &kernel,
            &[("content", text.as_bytes()), ("as", MEDIA.as_bytes())],
        )
    };
    encode(&"_:a <urn:p> _:a .\n".repeat(100)).unwrap();
    let distinct: String = (0..100)
        .map(|i| format!("_:a{i} <urn:p> _:a .\n"))
        .collect();
    let error = encode(&distinct).unwrap_err().to_string();
    for part in [
        "content",
        "4096",
        "distinct blank node labels",
        "Split",
        "JellyLimits::blank_node_bytes",
    ] {
        assert!(error.contains(part), "{error}");
    }
}

#[test]
fn explicit_turtle_overrides_xml_sniffing_and_source_media() {
    // <urn:s> can also be an XML element name.
    let space = ikigai_rdf::space_with_jelly().bind(
        Exact::new("urn:test:xml"),
        Source {
            media: "application/rdf+xml",
            bytes: TTL.as_bytes().to_vec(),
        },
    );
    let kernel = Kernel::new(Arc::new(space));
    for input in [
        ("content", TTL.as_bytes()),
        ("src", "urn:test:xml".as_bytes()),
    ] {
        let output = issue(
            &kernel,
            &[
                input,
                ("from", b"text/turtle"),
                ("as", b"application/n-quads"),
            ],
        )
        .unwrap();
        assert_eq!(output.bytes, TTL.as_bytes());
    }
}

fn route(
    kernel: &Kernel,
    endpoint: &str,
    input: &[u8],
    target: &str,
) -> ikigai_core::Result<Representation> {
    let req = Request::new(Verb::Source, Iri::parse(endpoint).unwrap())
        .with_arg("content", ArgRef::Inline(input.to_vec()))
        .with_arg("as", ArgRef::Inline(target.as_bytes().to_vec()));
    block_on(kernel.issue(req, &Capability::root()))
}

#[test]
fn host_limits_reach_every_jelly_route() {
    let normal = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly()));
    let binary = route(&normal, "urn:rdf:jelly-graph", TTL.as_bytes(), MEDIA).unwrap();
    let limits = JellyLimits::default().with_frame_bytes(1);
    let kernel = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly_limits(limits)));
    for (endpoint, input, target) in [
        ("urn:rdf:transrept", TTL.as_bytes(), MEDIA),
        ("urn:rdf:jelly-graph", TTL.as_bytes(), MEDIA),
        ("urn:rdf:jelly-dataset", NQ.as_bytes(), MEDIA),
        ("urn:rdf:jelly-decoder", &binary.bytes[..], "text/turtle"),
    ] {
        let error = route(&kernel, endpoint, input, target)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("JellyLimits::frame_bytes"),
            "{endpoint}: {error}"
        );
    }
}

#[test]
fn decoder_writes_trig_for_a_named_graph() {
    let kernel = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly()));
    let binary = route(&kernel, "urn:rdf:jelly-dataset", NQ.as_bytes(), MEDIA).unwrap();
    let text = route(
        &kernel,
        "urn:rdf:jelly-decoder",
        &binary.bytes,
        "application/trig",
    )
    .unwrap();
    assert_eq!(text.repr_type.media_type, "application/trig");
    assert!(text.bytes.contains(&b'{'));
    let parsed = oxrdfio::RdfParser::from_format(oxrdfio::RdfFormat::TriG)
        .for_slice(&text.bytes)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].graph_name.to_string(), "<urn:g>");
}

#[test]
fn cacheable_jelly_tracks_source_invalidation() {
    use ikigai_core::{Expiry, FnEndpoint};
    use std::sync::atomic::{AtomicUsize, Ordering};
    for body in [false, true] {
        let reads = Arc::new(AtomicUsize::new(0));
        let counter = reads.clone();
        let space = ikigai_rdf::space_with_jelly().bind(
            Exact::new("urn:test:cell"),
            FnEndpoint::new("cell", move |_: &Invocation<'_>| {
                let n = counter.fetch_add(1, Ordering::SeqCst);
                Ok(Representation::new(
                    ReprType::new("text/turtle"),
                    format!("<urn:s> <urn:p> <urn:o{n}> .").into_bytes(),
                )
                .cacheable()
                .depends_on("urn:test:state"))
            }),
        );
        let kernel = Kernel::new(Arc::new(space));
        let read = || {
            let req = request(&[("src", b"urn:test:cell"), ("as", MEDIA.as_bytes())]);
            let answer = if body {
                let answer = block_on(kernel.issue_body(req, &Capability::root())).unwrap();
                assert_eq!(answer.expiry, Expiry::Never);
                block_on(answer.collect(100_000)).unwrap()
            } else {
                block_on(kernel.issue(req, &Capability::root())).unwrap()
            };
            assert_eq!(answer.expiry, Expiry::Never);
            decode_jelly(&answer.bytes, JellyLimits::default(), "content")
                .unwrap()
                .quads[0]
                .object
                .to_string()
        };
        assert_eq!(read(), "<urn:o0>");
        assert_eq!(read(), "<urn:o0>");
        assert_eq!(reads.load(Ordering::SeqCst), 1);
        kernel.cut("urn:test:state");
        assert_eq!(read(), "<urn:o1>");
        assert_eq!(reads.load(Ordering::SeqCst), 2);
    }
}

#[test]
fn opt_in_refusals_name_the_next_step() {
    let kernel = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly()));
    let binary = route(&kernel, "urn:rdf:jelly-graph", TTL.as_bytes(), MEDIA).unwrap();
    let error = route(&kernel, "urn:rdf:transrept", &binary.bytes, "text/turtle")
        .unwrap_err()
        .to_string();
    assert!(error.contains("from=application/x-jelly-rdf"), "{error}");
    let error = route(&kernel, "urn:rdf:jelly-graph", NQ.as_bytes(), MEDIA)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("urn:rdf:jelly-dataset") && !error.contains("from="),
        "{error}"
    );
    let error = route(&kernel, "urn:rdf:transrept", TTL.as_bytes(), "text/unknown")
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("text/unknown") && error.contains(MEDIA),
        "{error}"
    );
}

#[test]
fn opt_in_space_names_itself_and_describes_jelly() {
    use ikigai_core::Space;
    let space = ikigai_rdf::space_with_jelly();
    assert_eq!(space.id().unwrap().as_str(), "urn:iki:space:rdf-jelly");
    assert_ne!(space.id(), ikigai_rdf::space().id());
    let kernel = Kernel::new(Arc::new(space));
    let description = kernel.describe_pattern("urn:rdf:transrept").unwrap();
    assert!(description.outputs.iter().any(|output| output == MEDIA));
    for name in ["as", "from"] {
        let input = description
            .inputs
            .iter()
            .find(|input| input.name == name)
            .unwrap();
        assert!(input.summary.contains(MEDIA), "{}", input.summary);
    }
}

#[test]
fn jelly_input_cannot_be_converted_to_jelly() {
    let kernel = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly()));
    let binary = issue(
        &kernel,
        &[("content", TTL.as_bytes()), ("as", MEDIA.as_bytes())],
    )
    .unwrap();
    let error = issue(
        &kernel,
        &[
            ("content", &binary.bytes),
            ("from", MEDIA.as_bytes()),
            ("as", MEDIA.as_bytes()),
        ],
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("already Jelly"), "{error}");
}

#[test]
fn unknown_source_type_encodes_as_quads() {
    let kernel = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly().bind(
        Exact::new("urn:test:unknown"),
        Source {
            media: "application/octet-stream",
            bytes: NQ.as_bytes().to_vec(),
        },
    )));
    let result = issue(
        &kernel,
        &[("src", b"urn:test:unknown"), ("as", MEDIA.as_bytes())],
    )
    .unwrap();
    let decoded = decode_jelly(&result.bytes, JellyLimits::default(), "content").unwrap();
    assert_eq!(decoded.physical, Some(Physical::Quads));
    assert_eq!(decoded.quads[0].graph_name.to_string(), "<urn:g>");
}

#[test]
fn late_stream_parse_error_carries_jelly_hint() {
    use futures::{StreamExt, TryStreamExt};
    use ikigai_core::{ByteStream, Bytes, ContentId, MemoryContentStore, Replay};
    struct Input;
    impl Replay for Input {
        fn open(&self) -> ByteStream {
            Box::pin(futures::stream::iter([
                Ok(Bytes::from(format!(
                    "@prefix ex: <urn:> .\n{}",
                    TTL.repeat(100)
                ))),
                Ok(Bytes::from_static(b"<urn:broken> invalid .\n")),
            ]))
        }
        fn len_hint(&self) -> Option<u64> {
            Some(
                (b"@prefix ex: <urn:> .\n".len()
                    + TTL.len() * 100
                    + b"<urn:broken> invalid .\n".len()) as u64,
            )
        }
        fn validator(&self) -> Option<ContentId> {
            Some(ContentId::of(
                format!(
                    "@prefix ex: <urn:> .\n{}<urn:broken> invalid .\n",
                    TTL.repeat(100)
                )
                .as_bytes(),
            ))
        }
    }
    let store = Arc::new(MemoryContentStore::new(1 << 20));
    let held = store.put_replay(Input).unwrap();
    let kernel = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly())).with_content_store(store);
    let req = Request::new(Verb::Source, Iri::parse("urn:rdf:transrept").unwrap())
        .with_arg("content", ArgRef::Content(held.id()))
        .with_arg("as", ArgRef::Inline(b"application/n-triples".to_vec()));
    let result = block_on(kernel.issue_body(req, &Capability::root())).unwrap();
    let mut output = result.bytes.into_stream();
    assert!(!block_on(output.next()).unwrap().unwrap().is_empty());
    let error = block_on(output.try_collect::<Vec<_>>())
        .unwrap_err()
        .to_string();
    assert!(error.contains("from=application/x-jelly-rdf"), "{error}");
}

#[test]
fn jelly_hint_follows_a_complete_sentence() {
    let kernel = Kernel::new(Arc::new(ikigai_rdf::space_with_jelly()));
    let error = issue(&kernel, &[("content", &[0xff]), ("as", b"text/turtle")])
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("not valid UTF-8. If content is Jelly, add from=application/x-jelly-rdf."),
        "{error}"
    );
}
