//! Fixtures shared by unit tests across modules.
#![allow(clippy::unwrap_used)]

/// The smallest post JSON that deserializes into a `Post`, with `id_string` set
/// to `id`. Tests mutate the returned value (content, trail, tags, ...) before
/// deserializing it.
pub fn post_json(id: &str) -> serde_json::Value {
    serde_json::json!({
        "id_string": id,
        "blog_name": "test",
        "post_url": format!("https://test.tumblr.com/post/{id}"),
        "type": "text",
        "timestamp": 1700000000,
        "scheduled_publish_time": 0,
        "note_count": 0,
        "reblog_key": "abc",
        "is_blocks_post_format": true,
        "followed": false,
        "liked": false,
        "can_like": false,
        "can_reblog": false,
        "can_reply": false,
        "can_send_in_message": false,
        "can_mute": false,
        "display_avatar": false,
        "interactability_reblog": "",
        "is_blazed": false,
        "is_blaze_pending": false,
        "can_ignite": false,
        "can_blaze": false,
        "muted": false,
        "mute_end_timestamp": 0,
        "content": [],
        "trail": [],
        "tags": [],
        "layout": []
    })
}

/// The error crabrave returns for a response with the given HTTP status, whose
/// JSON envelope reports `envelope_status`. crabrave's error variants can't be
/// constructed outside that crate, so this takes one from a real exchange with
/// a loopback server. An HTTP 429 asks for no wait.
pub async fn crab_error(http_status: u16, envelope_status: u16) -> crabrave::CrabError {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let client = crabrave::Crabrave::builder()
        .consumer_key("key")
        .access_token("token")
        .base_url(base_url)
        .build()
        .unwrap();

    let serve = async {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            request.push(stream.read_u8().await.unwrap());
        }
        let body = format!(r#"{{"meta":{{"status":{envelope_status},"msg":"test"}},"response":[]}}"#);
        let response = format!(
            "HTTP/1.1 {http_status} Test\r\nRetry-After: 0\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).await.unwrap();
    };
    let call = client.get::<serde_json::Value, ()>("test", None);
    let (_, result) = tokio::join!(serve, call);
    result.unwrap_err()
}
