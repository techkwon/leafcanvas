use lc_wasm::native::NativeService;
use std::sync::{Condvar, Mutex};
use tauri::http::{Request, Response, header};

/// Responses whose bodies may be alive at once. A sheet asks for all of its
/// pictures together; each body is also copied into the WebView stream, so an
/// unbounded burst multiplies peak memory.
const SLOTS: usize = 4;
static IN_FLIGHT: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// Runs `work` once fewer than `SLOTS` responses are being built or handed over.
pub fn with_slot<T>(work: impl FnOnce() -> T) -> T {
    let (count, freed) = &IN_FLIGHT;
    {
        let mut busy = count.lock().unwrap_or_else(|e| e.into_inner());
        while *busy >= SLOTS {
            busy = freed.wait(busy).unwrap_or_else(|e| e.into_inner());
        }
        *busy += 1;
    }
    struct Release;
    impl Drop for Release {
        fn drop(&mut self) {
            let (count, freed) = &IN_FLIGHT;
            let mut busy = count.lock().unwrap_or_else(|e| e.into_inner());
            *busy -= 1;
            freed.notify_one();
        }
    }
    let _release = Release;
    work()
}

pub fn respond(service: &NativeService, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        header::HeaderValue::from_static("http://tauri.localhost"),
    );
    #[cfg(debug_assertions)]
    if request
        .headers()
        .get(header::ORIGIN)
        .is_some_and(|o| o == "http://127.0.0.1:5173")
    {
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            header::HeaderValue::from_static("http://127.0.0.1:5173"),
        );
    }
    headers.insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        header::HeaderValue::from_static("Accept-Ranges, Content-Length, Content-Range"),
    );
    headers.insert(
        header::ACCEPT_RANGES,
        header::HeaderValue::from_static("bytes"),
    );
    let fail = |mut response: Response<Vec<u8>>, status: u16| {
        if let Ok(status) = tauri::http::StatusCode::from_u16(status) {
            *response.status_mut() = status;
        }
        response
    };
    if !matches!(request.method().as_str(), "GET" | "HEAD") {
        return fail(response, 405);
    }
    let parts: Vec<_> = request
        .uri()
        .path()
        .trim_start_matches('/')
        .split('/')
        .collect();
    if parts.len() != 3 || request.uri().query().is_some() {
        return fail(response, 404);
    }
    let (Ok(revision), Ok(entry)) = (parts[1].parse::<u64>(), parts[2].parse::<usize>()) else {
        return fail(response, 404);
    };
    if !parts
        .iter()
        .all(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
    {
        return fail(response, 404);
    }
    let range = match request.headers().get(header::RANGE) {
        Some(value) => match value.to_str() {
            Ok(value) => Some(value.to_string()),
            Err(_) => return fail(response, 416),
        },
        None => None,
    };
    match service.media(
        parts[0].to_string(),
        revision,
        entry,
        range,
        request.method() == "HEAD",
    ) {
        Ok(media) => {
            if let Ok(status) = tauri::http::StatusCode::from_u16(media.status) {
                *response.status_mut() = status;
            }
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                header::HeaderValue::from_static(media.mime),
            );
            if let Ok(value) = media.length.to_string().parse() {
                response.headers_mut().insert(header::CONTENT_LENGTH, value);
            }
            if let Some(range) = media.content_range
                && let Ok(value) = range.parse()
            {
                response.headers_mut().insert(header::CONTENT_RANGE, value);
            }
            *response.body_mut() = media.body;
            response
        }
        Err(_) => fail(response, 404),
    }
}
