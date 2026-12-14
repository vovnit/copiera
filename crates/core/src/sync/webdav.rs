//! WebDAV transport (Nextcloud, ownCloud, Synology, Fastmail, Koofr, Apache/nginx dav…).
//!
//! Only RFC 4918 basics are used — PROPFIND (depth 1), GET, PUT, DELETE, MKCOL — so it works
//! with every server. TLS uses rustls with the operating system's trust store
//! (`rustls-platform-verifier`), so self-hosted servers with a private CA installed on the
//! device just work.

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use quick_xml::events::Event;
use quick_xml::reader::Reader;
use ureq::Agent;
use ureq::http::{Method, Request};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use super::Transport;
use crate::engine::percent_decode;
use crate::error::{Error, Invalid, Result};

const MAX_DOWNLOAD: u64 = 256 * 1024 * 1024;

pub struct WebDavTransport {
    agent: Agent,
    /// Collection URL of the Copiera root, always ending with `/`.
    base: url::Url,
    auth: Option<String>,
}

impl WebDavTransport {
    /// `url` is the user's WebDAV folder; data is stored in its `Copiera/` sub-folder.
    pub fn new(url: &str, username: &str, password: &str) -> Result<Self> {
        let mut base = url::Url::parse(url.trim()).map_err(|_| Error::InvalidInput(Invalid::WebDavUrl))?;
        if !matches!(base.scheme(), "https" | "http") {
            return Err(Error::InvalidInput(Invalid::WebDavUrl));
        }
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        let base = base.join("Copiera/").map_err(|_| Error::InvalidInput(Invalid::WebDavUrl))?;
        let tls = TlsConfig::builder().provider(TlsProvider::Rustls).root_certs(RootCerts::PlatformVerifier).build();
        let agent: Agent = Agent::config_builder()
            .tls_config(tls)
            .allow_non_standard_methods(true)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .user_agent(concat!("Copiera/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        let auth = (!username.is_empty()).then(|| format!("Basic {}", B64.encode(format!("{username}:{password}"))));
        Ok(Self { agent, base, auth })
    }

    fn url(&self, path: &str) -> Result<url::Url> {
        let mut url = self.base.clone();
        {
            let mut segs = url.path_segments_mut().map_err(|_| Error::InvalidInput(Invalid::WebDavUrl))?;
            segs.pop_if_empty();
            for seg in path.split('/').filter(|s| !s.is_empty()) {
                if seg == "." || seg == ".." {
                    return Err(Error::InvalidInput(Invalid::UnsafePath));
                }
                segs.push(seg);
            }
        }
        Ok(url)
    }

    fn send(&self, method: &str, url: &url::Url, body: Option<&[u8]>, depth: Option<&str>) -> Result<(u16, Vec<u8>)> {
        let mut req = Request::builder()
            .method(Method::from_bytes(method.as_bytes()).map_err(|e| Error::Transport(e.to_string()))?)
            .uri(url.as_str());
        if let Some(auth) = &self.auth {
            req = req.header("Authorization", auth);
        }
        if let Some(d) = depth {
            req = req.header("Depth", d).header("Content-Type", "application/xml; charset=utf-8");
        }
        let mut resp = match body {
            Some(bytes) => self.agent.run(req.body(bytes).map_err(|e| Error::Transport(e.to_string()))?),
            None => self.agent.run(req.body(()).map_err(|e| Error::Transport(e.to_string()))?),
        }
        .map_err(|e| Error::Transport(e.to_string()))?;
        let status = resp.status().as_u16();
        let body = resp
            .body_mut()
            .with_config()
            .limit(MAX_DOWNLOAD)
            .read_to_vec()
            .map_err(|e| Error::Transport(e.to_string()))?;
        match status {
            401 | 403 => Err(Error::Transport("WebDAV authentication failed — check username and app password".into())),
            507 => Err(Error::Transport("the WebDAV server is out of space".into())),
            _ => Ok((status, body)),
        }
    }

    fn mkcol_all(&self, dir: &str) -> Result<()> {
        // Create the root (and any missing ancestors of the user's configured folder on HTTP 409)
        // plus each child segment; 405 means a collection already exists.
        self.ensure_collection(&self.base, 16)?;
        let mut acc = String::new();
        for seg in dir.split('/').filter(|s| !s.is_empty()) {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(seg);
            let mut url = self.url(&acc)?;
            url.set_path(&format!("{}/", url.path()));
            self.ensure_collection(&url, 16)?;
        }
        Ok(())
    }

    fn ensure_collection(&self, url: &url::Url, remaining_depth: u8) -> Result<()> {
        let (status, _) = self.send("MKCOL", url, None, None)?;
        if status == 409 && remaining_depth > 0 {
            if let Some(parent) = parent_collection(url) {
                self.ensure_collection(&parent, remaining_depth - 1)?;
                let (retry, _) = self.send("MKCOL", url, None, None)?;
                return check_mkcol(retry);
            }
        }
        check_mkcol(status)
    }
}

fn parent_collection(url: &url::Url) -> Option<url::Url> {
    let trimmed = url.path().trim_end_matches('/');
    let (parent_path, _) = trimmed.rsplit_once('/')?;
    if parent_path.is_empty() {
        return None;
    }
    let mut parent = url.clone();
    parent.set_path(&format!("{parent_path}/"));
    Some(parent)
}

fn check_mkcol(status: u16) -> Result<()> {
    match status {
        200..=299 | 405 => Ok(()),
        s => Err(Error::Transport(format!("MKCOL failed with HTTP {s}"))),
    }
}

const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/></d:prop></d:propfind>"#;

impl Transport for WebDavTransport {
    fn list(&self, dir: &str) -> Result<Vec<String>> {
        let mut url = self.url(dir)?;
        url.set_path(&format!("{}/", url.path().trim_end_matches('/')));
        let (status, body) = self.send("PROPFIND", &url, Some(PROPFIND_BODY.as_bytes()), Some("1"))?;
        match status {
            404 => Ok(Vec::new()),
            207 | 200 => parse_propfind(&String::from_utf8_lossy(&body), url.path()),
            s => Err(Error::Transport(format!("PROPFIND failed with HTTP {s}"))),
        }
    }

    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let (status, body) = self.send("GET", &self.url(path)?, None, None)?;
        match status {
            200 => Ok(Some(body)),
            404 | 410 => Ok(None),
            s => Err(Error::Transport(format!("GET failed with HTTP {s}"))),
        }
    }

    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        let url = self.url(path)?;
        let (status, _) = self.send("PUT", &url, Some(data), None)?;
        match status {
            200..=299 => Ok(()),
            404 | 409 => {
                let parent = path.rsplit_once('/').map_or("", |(p, _)| p);
                self.mkcol_all(parent)?;
                let (status, _) = self.send("PUT", &url, Some(data), None)?;
                if (200..300).contains(&status) {
                    Ok(())
                } else {
                    Err(Error::Transport(format!("PUT failed with HTTP {status}")))
                }
            }
            s => Err(Error::Transport(format!("PUT failed with HTTP {s}"))),
        }
    }

    fn delete(&self, path: &str) -> Result<()> {
        let (status, _) = self.send("DELETE", &self.url(path)?, None, None)?;
        match status {
            200..=299 | 404 | 410 => Ok(()),
            s => Err(Error::Transport(format!("DELETE failed with HTTP {s}"))),
        }
    }
}

/// Extracts child names from a multistatus response, skipping the collection itself.
fn parse_propfind(xml: &str, collection_path: &str) -> Result<Vec<String>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut hrefs = Vec::new();
    let mut in_href = false;
    let mut current = String::new();
    loop {
        match reader.read_event().map_err(|e| Error::Transport(format!("bad PROPFIND XML: {e}")))? {
            Event::Start(e) if e.local_name().as_ref() == "href" => {
                in_href = true;
                current.clear();
            }
            Event::Text(t) if in_href => current.push_str(&t.xml10_content()),
            Event::GeneralRef(r) if in_href => {
                let name = r.xml10_content();
                current.push_str(match name.as_ref() {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    "quot" => "\"",
                    "apos" => "'",
                    _ => "",
                });
            }
            Event::End(e) if e.local_name().as_ref() == "href" => {
                in_href = false;
                hrefs.push(std::mem::take(&mut current));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let own = percent_decode(collection_path.trim_end_matches('/'));
    let mut names = Vec::new();
    for href in hrefs {
        let path = match url::Url::parse(&href) {
            Ok(u) => u.path().to_owned(),
            Err(_) => href,
        };
        let path = percent_decode(path.trim_end_matches('/'));
        if path == own || path.is_empty() {
            continue;
        }
        if let Some(name) = path.rsplit('/').next().filter(|n| !n.is_empty()) {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nextcloud_multistatus() {
        let xml = r#"<?xml version="1.0"?>
        <d:multistatus xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">
          <d:response><d:href>/remote.php/dav/files/me/Copiera/devices/</d:href>
            <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
          <d:response><d:href>/remote.php/dav/files/me/Copiera/devices/0123456789abcdef0123456789abcdef/</d:href></d:response>
          <d:response><d:href>https://cloud.example.com/remote.php/dav/files/me/Copiera/devices/a%20b&amp;c.seg</d:href></d:response>
        </d:multistatus>"#;
        let names = parse_propfind(xml, "/remote.php/dav/files/me/Copiera/devices/").unwrap();
        assert_eq!(names, vec!["0123456789abcdef0123456789abcdef", "a b&c.seg"]);
    }

    #[test]
    fn builds_safe_urls() {
        let t = WebDavTransport::new("https://dav.example.com/files/me", "me", "pw").unwrap();
        assert_eq!(
            t.url("devices/x/1.seg").unwrap().as_str(),
            "https://dav.example.com/files/me/Copiera/devices/x/1.seg"
        );
        assert_eq!(t.url("blobs/a b").unwrap().as_str(), "https://dav.example.com/files/me/Copiera/blobs/a%20b");
        assert!(t.url("../etc").is_err());
        assert!(WebDavTransport::new("ftp://x", "", "").is_err());
    }

    #[test]
    fn sends_webdav_methods_over_http11() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;
        use std::sync::{Arc, Mutex};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let seen_srv = Arc::clone(&seen);
        let server = std::thread::spawn(move || {
            // Expected sequence: PUT (404), MKCOL root (201), MKCOL devices (201),
            // PUT retry (201), PROPFIND (207), GET (200), DELETE (204).
            let mut put_count = 0;
            for _ in 0..7 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut req_line = String::new();
                reader.read_line(&mut req_line).unwrap();
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap().to_owned();
                let path = parts.next().unwrap().to_owned();
                let mut content_len = 0usize;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
                if content_len > 0 {
                    let mut buf = vec![0u8; content_len];
                    reader.read_exact(&mut buf).unwrap();
                }
                seen_srv.lock().unwrap().push((method.clone(), path.clone()));
                let resp = match method.as_str() {
                    "PUT" if put_count == 0 => {
                        put_count += 1;
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                    }
                    "PUT" | "MKCOL" => {
                        "HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                    }
                    "PROPFIND" => {
                        let xml = r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:"><d:response><d:href>/dav/Copiera/devices/</d:href></d:response><d:response><d:href>/dav/Copiera/devices/1.seg</d:href></d:response></d:multistatus>"#;
                        format!(
                            "HTTP/1.1 207 Multi-Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            xml.len(),
                            xml
                        )
                    }
                    "GET" => "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello".to_owned(),
                    "DELETE" => "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
                    other => panic!("unexpected method {other}"),
                };
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });

        let t = WebDavTransport::new(&format!("http://{addr}/dav"), "user", "pass").unwrap();
        t.write("devices/1.seg", b"hello").unwrap();
        assert_eq!(t.list("devices").unwrap(), vec!["1.seg"]);
        assert_eq!(t.read("devices/1.seg").unwrap(), Some(b"hello".to_vec()));
        t.delete("devices/1.seg").unwrap();
        server.join().unwrap();

        let methods: Vec<String> = seen.lock().unwrap().iter().map(|(m, _)| m.clone()).collect();
        assert_eq!(methods, vec!["PUT", "MKCOL", "MKCOL", "PUT", "PROPFIND", "GET", "DELETE"]);
    }

    #[test]
    fn creates_missing_parent_collections_on_mkcol_409() {
        use std::collections::HashSet;
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;
        use std::sync::{Arc, Mutex};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let dirs = Arc::new(Mutex::new(HashSet::from(["/dav/files/user/".to_owned()])));
        let dirs_srv = Arc::clone(&dirs);
        let server = std::thread::spawn(move || {
            // PUT manifest (409) -> MKCOL .../copiera/Copiera/ (409) -> MKCOL .../copiera/ (201)
            // -> MKCOL .../copiera/Copiera/ (201) -> PUT manifest (201)
            for _ in 0..5 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut req_line = String::new();
                reader.read_line(&mut req_line).unwrap();
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap().to_owned();
                let path = parts.next().unwrap().to_owned();
                let mut content_len = 0usize;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
                if content_len > 0 {
                    let mut buf = vec![0u8; content_len];
                    reader.read_exact(&mut buf).unwrap();
                }
                let mut set = dirs_srv.lock().unwrap();
                let parent = {
                    let t = path.trim_end_matches('/');
                    let (p, _) = t.rsplit_once('/').unwrap();
                    format!("{p}/")
                };
                let status = match method.as_str() {
                    "MKCOL" => {
                        if set.contains(&path) {
                            "405 Method Not Allowed"
                        } else if set.contains(&parent) {
                            set.insert(path.clone());
                            "201 Created"
                        } else {
                            "409 Conflict"
                        }
                    }
                    "PUT" => {
                        if set.contains(&parent) {
                            "201 Created"
                        } else {
                            "409 Conflict"
                        }
                    }
                    other => panic!("unexpected method {other}"),
                };
                let resp = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });

        let t = WebDavTransport::new(&format!("http://{addr}/dav/files/user/copiera"), "user", "pass").unwrap();
        t.write("manifest.json", b"{}").unwrap();
        server.join().unwrap();

        let created = dirs.lock().unwrap();
        assert!(created.contains("/dav/files/user/copiera/"));
        assert!(created.contains("/dav/files/user/copiera/Copiera/"));
    }
}
