#![cfg(all(feature = "jelly", feature = "transrept"))]

use futures::{executor::block_on, stream};
use ikigai_core::{
    Body, Bytes, Description, Endpoint, EndpointSpace, Error, Exact, Invocation, Iri, Kernel,
    ReprType, Representation, Verb,
};
use ikigai_rdf::jelly::{
    body::{decode_body, encode_body, TextTarget},
    JellyLimits, Physical,
};
use std::sync::Arc;

fn frame() -> Bytes {
    block_on(
        encode_body(
            Body::from(b"<urn:s> <urn:p> <urn:o> .\n".to_vec()),
            Physical::Triples,
            JellyLimits::default(),
        )
        .collect(100_000),
    )
    .unwrap()
}

fn decode_with_error(bytes: Bytes, error: String) -> String {
    let input = Body::once(stream::iter(vec![Ok(bytes), Err(Error::Endpoint(error))]));
    block_on(decode_body(input, TextTarget::NQuads, JellyLimits::default()).collect(100_000))
        .unwrap_err()
        .to_string()
}

#[test]
fn wire_without_end_reaches_the_jelly_reader_as_an_error() {
    use ikigai_wire::{write_body_frame, BodyFrame, BodyReader};
    let frame = frame();
    let mut wire = Vec::new();
    write_body_frame(&mut wire, &BodyFrame::Chunk(frame.clone())).unwrap();
    let mut reader = BodyReader::new(&wire[..], None);
    let received = reader.next_chunk().unwrap().unwrap();
    assert_eq!(received, frame);
    let error = reader.next_chunk().unwrap_err();
    let error = decode_with_error(received, format!("wire: {error}"));
    assert!(error.contains("wire:"), "{error}");
}

struct Broken(Bytes);
#[async_trait::async_trait]
impl Endpoint for Broken {
    async fn invoke(&self, inv: &Invocation<'_>) -> ikigai_core::Result<Representation> {
        self.invoke_body(inv).await?.collect(100_000).await
    }
    async fn invoke_body(&self, _: &Invocation<'_>) -> ikigai_core::Result<Representation<Body>> {
        let input = Body::once(stream::iter(vec![
            Ok(self.0.clone()),
            Err(Error::Endpoint("source failed".into())),
        ]));
        Ok(Representation::from_body(
            ReprType::new("application/x-jelly-rdf"),
            input,
        ))
    }
    fn describe(&self) -> Description {
        Description::new("broken").verb(Verb::Source)
    }
}

#[tokio::test]
async fn web_omits_the_final_chunk_after_a_jelly_frame() {
    use ikigai_web::{public_cap, write_http_door_answer, EdgeConfig, HttpDoor, HttpRequest};
    use tokio::io::AsyncReadExt;
    let expected = frame();
    let space = EndpointSpace::new().bind(Exact::new("urn:test:broken"), Broken(expected.clone()));
    let kernel = Arc::new(Kernel::new(Arc::new(space)));
    let door = HttpDoor::new(kernel, public_cap(), EdgeConfig::default());
    let request = HttpRequest {
        method: "GET".into(),
        path: "/".into(),
        raw_target: "/".into(),
        query: vec![],
        headers: vec![],
        body: vec![],
        peer: None,
    };
    let answer = door
        .answer_at(request, Iri::parse("urn:test:broken").unwrap())
        .await;
    let (mut client, mut server) = tokio::io::duplex(64 * 1024);
    let mut bytes = Vec::new();
    let (write, read) = tokio::join!(
        async {
            let result = write_http_door_answer(
                &mut server,
                http::Version::HTTP_11,
                answer,
                &EdgeConfig::default(),
            )
            .await;
            drop(server);
            result
        },
        client.read_to_end(&mut bytes)
    );
    read.unwrap();
    assert!(write.is_err(), "the writer must report the failed body");
    let head_end = bytes.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let head = String::from_utf8_lossy(&bytes[..head_end]).to_lowercase();
    assert!(head.contains("transfer-encoding: chunked"), "{head}");
    let body = &bytes[head_end..];
    let line = body.windows(2).position(|w| w == b"\r\n").unwrap();
    let length = usize::from_str_radix(std::str::from_utf8(&body[..line]).unwrap(), 16).unwrap();
    assert_eq!(&body[line + 2..line + 2 + length], expected.as_ref());
    assert!(!body.ends_with(b"0\r\n\r\n"));
    let error = decode_with_error(
        expected,
        "HTTP response ended before its final chunk".into(),
    );
    assert!(error.contains("before its final chunk"), "{error}");
}
