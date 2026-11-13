#[cfg(all(target_os = "macos", feature = "wry"))]
pub(crate) struct NativeHttpResultMatch<'a> {
  pub(super) action: u8,
  pub(super) job: &'a str,
  pub(super) chunk: Option<u32>,
  pub(super) operation: Option<&'a str>,
  pub(super) payload: Option<&'a [u8]>,
}
#[cfg(all(target_os = "macos", feature = "wry"))]
impl NativeHttpResultMatch<'_> {
  pub(crate) fn command(&self) -> &'static str {
    match self.action {
      0 => "fetch_format_job_result",
      1 => "acknowledge_format_job_result",
      3 => "read_session_presentation",
      4 => "project_retained_format_evidence",
      _ => "discard_format_job_result",
    }
  }
}
#[cfg(all(target_os = "macos", feature = "wry"))]
pub(crate) fn borrowed_http_result<'a>(
  input: &'a dyn tauri_runtime::webview::NativeHttpBorrowedInput,
  key: &str,
) -> Option<NativeHttpResultMatch<'a>> {
  if !input.method_is_post()
    || !input.header_matches("Tauri-Invoke-Key", key)
    || !input.header_matches("Content-Type", "application/json")
    || input.uri_len() > 8192
  {
    return None;
  }
  let mut action = None;
  for (index, command) in [
    "fetch_format_job_result",
    "acknowledge_format_job_result",
    "discard_format_job_result",
    "read_session_presentation",
    "project_retained_format_evidence",
  ]
  .into_iter()
  .enumerate()
  {
    let prefix = "ipc://localhost/";
    if input.uri_len() == prefix.len() + command.len()
      && prefix
        .bytes()
        .chain(command.bytes())
        .enumerate()
        .all(|(i, b)| input.uri_ascii(i) == Some(b))
    {
      action = Some(index as u8);
    }
  }
  let action = action?;
  let body = input.body()?;
  if body.is_empty()
    || body.len() > if action == 4 { 65536 } else { 4096 }
    || std::str::from_utf8(body).is_err()
  {
    return None;
  }
  // Exact existing finite DTO grammar; strings are borrowed directly from
  // immutable NSData. No serde_json::Value/Error, UTF8 String or owned IDs.
  struct P<'a> {
    b: &'a [u8],
    at: usize,
  }
  impl<'a> P<'a> {
    fn ws(&mut self) {
      while self.b.get(self.at).is_some_and(u8::is_ascii_whitespace) {
        self.at += 1;
      }
    }
    fn eat(&mut self, v: u8) -> Option<()> {
      self.ws();
      if *self.b.get(self.at)? != v {
        return None;
      }
      self.at += 1;
      Some(())
    }
    fn text(&mut self) -> Option<&'a str> {
      self.eat(b'"')?;
      let start = self.at;
      loop {
        match *self.b.get(self.at)? {
          b'"' => {
            let text = std::str::from_utf8(&self.b[start..self.at]).ok()?;
            self.at += 1;
            return Some(text);
          }
          b'\\' | 0..=31 | 127..=255 => return None,
          _ => self.at += 1,
        }
      }
    }
    fn raw_text(&mut self) -> Option<()> {
      self.eat(b'"')?;
      loop {
        match *self.b.get(self.at)? {
          b'"' => {
            self.at += 1;
            return Some(());
          }
          b'\\' => {
            self.at += 1;
            match *self.b.get(self.at)? {
              b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => self.at += 1,
              b'u' => {
                self.at += 1;
                for _ in 0..4 {
                  if !self.b.get(self.at)?.is_ascii_hexdigit() {
                    return None;
                  }
                  self.at += 1;
                }
              }
              _ => return None,
            }
          }
          0..=31 => return None,
          _ => self.at += 1,
        }
      }
    }
    fn raw_value(&mut self, depth: usize) -> Option<()> {
      if depth >= 128 {
        return None;
      }
      self.ws();
      match *self.b.get(self.at)? {
        b'"' => self.raw_text(),
        b'{' | b'[' => {
          let object = self.b[self.at] == b'{';
          let close = if object { b'}' } else { b']' };
          self.at += 1;
          self.ws();
          if self.b.get(self.at) == Some(&close) {
            self.at += 1;
            return Some(());
          }
          loop {
            if object {
              self.raw_text()?;
              self.eat(b':')?;
            }
            self.raw_value(depth + 1)?;
            self.ws();
            if self.b.get(self.at) == Some(&close) {
              self.at += 1;
              return Some(());
            }
            self.eat(b',')?;
          }
        }
        b't' | b'f' | b'n' => {
          let literal: &[u8] = match self.b[self.at] {
            b't' => b"true",
            b'f' => b"false",
            _ => b"null",
          };
          if self.b.get(self.at..self.at + literal.len())? != literal {
            return None;
          }
          self.at += literal.len();
          Some(())
        }
        b'-' | b'0'..=b'9' => {
          if self.b[self.at] == b'-' {
            self.at += 1;
          }
          match *self.b.get(self.at)? {
            b'0' => self.at += 1,
            b'1'..=b'9' => {
              self.at += 1;
              while self.b.get(self.at).is_some_and(u8::is_ascii_digit) {
                self.at += 1;
              }
            }
            _ => return None,
          }
          if self.b.get(self.at) == Some(&b'.') {
            self.at += 1;
            let start = self.at;
            while self.b.get(self.at).is_some_and(u8::is_ascii_digit) {
              self.at += 1;
            }
            if start == self.at {
              return None;
            }
          }
          if self
            .b
            .get(self.at)
            .is_some_and(|b| matches!(b, b'e' | b'E'))
          {
            self.at += 1;
            if self
              .b
              .get(self.at)
              .is_some_and(|b| matches!(b, b'+' | b'-'))
            {
              self.at += 1;
            }
            let start = self.at;
            while self.b.get(self.at).is_some_and(u8::is_ascii_digit) {
              self.at += 1;
            }
            if start == self.at {
              return None;
            }
          }
          Some(())
        }
        _ => None,
      }
    }
    fn raw_object(&mut self) -> Option<&'a [u8]> {
      self.ws();
      let start = self.at;
      if self.b.get(start) != Some(&b'{') {
        return None;
      }
      self.raw_value(0)?;
      self.b.get(start..self.at)
    }
    fn uint(&mut self) -> Option<u32> {
      self.ws();
      let start = self.at;
      let mut n = 0u32;
      while let Some(b) = self.b.get(self.at).copied().filter(u8::is_ascii_digit) {
        n = n.checked_mul(10)?.checked_add(u32::from(b - b'0'))?;
        self.at += 1;
      }
      if start == self.at || self.at - start > 1 && self.b[start] == b'0' {
        None
      } else {
        Some(n)
      }
    }
  }
  if action == 4 {
    let mut p = P { b: body, at: 0 };
    p.eat(b'{')?;
    if p.text()? != "request" {
      return None;
    }
    p.eat(b':')?;
    p.eat(b'{')?;
    let (mut operation, mut job, mut payload) = (None, None, None);
    let mut seen = 0u8;
    loop {
      let key = p.text()?;
      p.eat(b':')?;
      let bit = match key {
        "operationKey" => {
          operation = Some(p.text()?);
          1
        }
        "sessionHandle" => {
          job = Some(p.text()?);
          2
        }
        "privatePayload" => {
          payload = Some(p.raw_object()?);
          4
        }
        _ => return None,
      };
      if seen & bit != 0 {
        return None;
      }
      seen |= bit;
      p.ws();
      if p.b.get(p.at) == Some(&b'}') {
        break;
      }
      p.eat(b',')?;
    }
    p.eat(b'}')?;
    p.eat(b'}')?;
    p.ws();
    let (operation, job, payload) = (operation?, job?, payload?);
    if p.at != body.len()
      || [operation, job].into_iter().any(|id| {
        id.is_empty()
          || id.len() > 128
          || id
            .bytes()
            .any(|b| !b.is_ascii_alphanumeric() && !b"._+-".contains(&b))
      })
    {
      return None;
    }
    return Some(NativeHttpResultMatch {
      action,
      job,
      chunk: None,
      operation: Some(operation),
      payload: Some(payload),
    });
  }
  if action == 3 {
    let mut p = P { b: body, at: 0 };
    p.eat(b'{')?;
    if p.text()? != "sessionHandle" {
      return None;
    }
    p.eat(b':')?;
    let job = p.text()?;
    p.eat(b'}')?;
    p.ws();
    if p.at != body.len()
      || job.is_empty()
      || job.len() > 128
      || job
        .bytes()
        .any(|b| !b.is_ascii_alphanumeric() && !b"._+-".contains(&b))
    {
      return None;
    }
    // The SAME borrowed lookup slot names the exact existing Session here;
    // it is not a Job/source authority and cannot create a new current alone.
    return Some(NativeHttpResultMatch {
      action,
      job,
      chunk: None,
      operation: None,
      payload: None,
    });
  }
  let mut p = P { b: body, at: 0 };
  p.eat(b'{')?;
  if p.text()? != "request" {
    return None;
  }
  p.eat(b':')?;
  p.eat(b'{')?;
  let (mut job, mut payload, mut chunk) = (None, None, None);
  let mut seen = 0u8;
  loop {
    let name = p.text()?;
    p.eat(b':')?;
    let bit = match name {
      "jobId" => {
        job = Some(p.text()?);
        1
      }
      "payloadKind" if action == 0 => {
        payload = Some(p.text()?);
        2
      }
      "evidenceChunk" if action == 0 => {
        chunk = Some(p.uint()?);
        4
      }
      _ => return None,
    };
    if seen & bit != 0 {
      return None;
    }
    seen |= bit;
    p.ws();
    if p.b.get(p.at) == Some(&b'}') {
      break;
    }
    p.eat(b',')?;
  }
  p.eat(b'}')?;
  p.eat(b'}')?;
  p.ws();
  if p.at != body.len() || action == 0 && payload != Some("json") {
    return None;
  }
  let job = job?;
  if job.is_empty()
    || job.len() > 128
    || job
      .bytes()
      .any(|b| !b.is_ascii_alphanumeric() && !b"._+-".contains(&b))
  {
    return None;
  }
  Some(NativeHttpResultMatch {
    action,
    job,
    chunk,
    operation: None,
    payload: None,
  })
}

#[cfg(all(test, target_os = "macos", feature = "wry"))]
mod borrowed_http_tests {
  use super::*;
  struct Input<'a> {
    command: &'a str,
    body: &'a [u8],
    key: &'a str,
  }
  impl tauri_runtime::webview::NativeHttpBorrowedInput for Input<'_> {
    fn method_is_post(&self) -> bool {
      true
    }
    fn uri_len(&self) -> usize {
      "ipc://localhost/".len() + self.command.len()
    }
    fn uri_ascii(&self, i: usize) -> Option<u8> {
      b"ipc://localhost/"
        .iter()
        .chain(self.command.as_bytes())
        .nth(i)
        .copied()
    }
    fn body(&self) -> Option<&[u8]> {
      Some(self.body)
    }
    fn header_matches(&self, name: &str, expected: &str) -> bool {
      match name {
        "Tauri-Invoke-Key" => self.key == expected,
        "Content-Type" => expected == "application/json",
        _ => false,
      }
    }
    fn origin_is_loaded_root(&self) -> bool {
      true
    }
    fn origin_matches_ascii(&self, _: &str) -> bool {
      true
    }
    fn handler_layout(&self) -> std::alloc::Layout {
      std::alloc::Layout::new::<Self>()
    }
  }
  #[test]
  fn actual_http_result_dto_is_borrowed_and_order_independent() {
    let input = Input {
      command: "fetch_format_job_result",
      body: br#"{"request":{"evidenceChunk":3,"payloadKind":"json","jobId":"job-1"}}"#,
      key: "real-key",
    };
    let matched = borrowed_http_result(&input, "real-key").unwrap();
    assert_eq!(matched.command(), input.command);
    assert_eq!(matched.job, "job-1");
    assert_eq!(matched.chunk, Some(3));
    let start = input.body.as_ptr() as usize;
    let end = start + input.body.len();
    assert!((start..end).contains(&(matched.job.as_ptr() as usize)));
  }
  #[test]
  fn actual_http_result_rejects_wrong_key_duplicates_and_unknown_fields() {
    for body in [
      &br#"{"request":{"jobId":"j","jobId":"k","payloadKind":"json"}}"#[..],
      &br#"{"request":{"jobId":"j","payloadKind":"json","funding":4}}"#[..],
      &br#"{"request":{"jobId":"j","payloadKind":"json","evidenceChunk":01}}"#[..],
      &br#"{"request":{"jobId":"j","payloadKind":"binary"}}"#[..],
      &br#"{"request":{"jobId":"j","payloadKind":"json"}},null"#[..],
    ] {
      let input = Input {
        command: "fetch_format_job_result",
        body,
        key: "real-key",
      };
      assert!(borrowed_http_result(&input, "real-key").is_none());
    }
    let input = Input {
      command: "acknowledge_format_job_result",
      body: br#"{"request":{"jobId":"j"}}"#,
      key: "wrong",
    };
    assert!(borrowed_http_result(&input, "real-key").is_none());
  }
  #[test]
  fn actual_http_session_presentation_borrows_exact_existing_flat_dto() {
    let input = Input {
      command: "read_session_presentation",
      body: br#"{"sessionHandle":"session-handle-1"}"#,
      key: "k",
    };
    let matched = borrowed_http_result(&input, "k").unwrap();
    assert_eq!(matched.command(), input.command);
    assert_eq!(matched.job, "session-handle-1");
    let start = input.body.as_ptr() as usize;
    assert!((start..start + input.body.len()).contains(&(matched.job.as_ptr() as usize)));
    for body in [
      &br#"{"request":{"sessionHandle":"session-handle-1"}}"#[..],
      &br#"{"sessionHandle":"session-handle-1","sessionHandle":"session-handle-2"}"#[..],
      &br#"{"sessionHandle":"session-handle-1","funding":1}"#[..],
    ] {
      let input = Input { body, ..input };
      assert!(borrowed_http_result(&input, "k").is_none());
    }
  }
  #[test]
  fn actual_http_projection_borrows_raw_payload_without_a_value_decoder() {
    let body = br#"{"request":{"privatePayload":{"kind":"document","nested":[true,false,null,-1.25e+2,{"escaped":"a\n\u4e00"}]},"sessionHandle":"session-handle-1","operationKey":"parquet.document"}}"#;
    let input = Input {
      command: "project_retained_format_evidence",
      body,
      key: "k",
    };
    let matched = borrowed_http_result(&input, "k").unwrap();
    assert_eq!(matched.command(), input.command);
    assert_eq!(matched.operation, Some("parquet.document"));
    assert_eq!(matched.job, "session-handle-1");
    let payload = matched.payload.unwrap();
    assert_eq!(
      payload,
      br#"{"kind":"document","nested":[true,false,null,-1.25e+2,{"escaped":"a\n\u4e00"}]}"#
    );
    let start = body.as_ptr() as usize;
    assert!((start..start + body.len()).contains(&(payload.as_ptr() as usize)));
    for body in [
      &br#"{"request":{"operationKey":"p","sessionHandle":"s","privatePayload":{"x":01}}}"#[..],
      &br#"{"request":{"operationKey":"p","sessionHandle":"s","privatePayload":{"x":1e}}}"#[..],
      &br#"{"request":{"operationKey":"p","sessionHandle":"s","privatePayload":{"x":[1,]}}}"#[..],
      &br#"{"request":{"operationKey":"p","sessionHandle":"s","privatePayload":[]}}"#[..],
      &br#"{"request":{"operationKey":"p","sessionHandle":"s","privatePayload":{},"sessionHandle":"t"}}"#[..],
      &br#"{"request":{"operationKey":"p","sessionHandle":"s","privatePayload":{},"funding":1}}"#[..],
    ] {
      let input = Input { body, ..input };
      assert!(borrowed_http_result(&input, "k").is_none());
    }
  }
  #[test]
  fn actual_http_ack_discard_accept_only_original_job_request() {
    for command in ["acknowledge_format_job_result", "discard_format_job_result"] {
      let input = Input {
        command,
        body: br#"{"request":{"jobId":"j"}}"#,
        key: "k",
      };
      assert_eq!(
        borrowed_http_result(&input, "k").unwrap().command(),
        command
      );
      let input = Input {
        command,
        body: br#"{"request":{"jobId":"j","payloadKind":"json"}}"#,
        key: "k",
      };
      assert!(borrowed_http_result(&input, "k").is_none());
    }
  }
}
