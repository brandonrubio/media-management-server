//! Another Media Inventory server as the data source, through its public
//! API. This is how a hosted front end, the desktop app, the CLI or the MCP
//! server can work on data that stays on a server the user owns.

use serde::Deserialize;
use serde_json::{Value, json};

use super::{NewCover, NewImage, Restored, Result, Store, StoreError};
use crate::archive::ImportReport;
use crate::client::{ApiClient, encode};
use crate::model::{Copy, CopyInput, Cover, CoverStatus, Photo, Work, WorkInput};

/// Inventory data on another server.
pub struct RemoteStore {
    api: ApiClient,
}

#[derive(Deserialize)]
struct Page {
    items: Vec<Work>,
    #[serde(default)]
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
pub struct Meta {
    pub name: String,
    pub version: String,
    pub api_version: u32,
}

impl RemoteStore {
    /// Connects and checks the server speaks a compatible API version.
    pub fn connect(base: &str, token: Option<&str>) -> Result<Self> {
        let api = ApiClient::new(base, token);
        let meta: Meta = api.get("/meta")?;
        if meta.api_version != 1 {
            return Err(StoreError::Unsupported(format!(
                "{} speaks API version {}, this app speaks 1",
                api.base(),
                meta.api_version
            )));
        }
        Ok(Self { api })
    }

    pub fn api(&self) -> &ApiClient {
        &self.api
    }

    fn work_body(work: &WorkInput, copies: &[CopyInput]) -> Value {
        let mut body = work.to_draft();
        body.insert("category".into(), Value::from(work.category.key()));
        if !copies.is_empty() {
            body.insert(
                "copies".into(),
                Value::Array(copies.iter().map(|c| Value::Object(c.to_draft())).collect()),
            );
        }
        Value::Object(body)
    }

    fn upload(&self, path: &str, image: &NewImage<'_>) -> Result<crate::client::HttpResponse> {
        self.api.request(
            "POST",
            path,
            Some(image.kind.mime_type()),
            Some(image.data),
            None,
        )
    }
}

impl Store for RemoteStore {
    fn describe(&self) -> String {
        format!("Media Inventory server {}", self.api.base())
    }

    fn list_works(&mut self) -> Result<Vec<Work>> {
        let mut works = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let path = match &cursor {
                Some(c) => format!("/works?limit=500&cursor={}", encode(c)),
                None => "/works?limit=500".to_owned(),
            };
            let page: Page = self.api.get(&path)?;
            works.extend(page.items);
            match page.next_cursor {
                Some(next) if Some(&next) != cursor.as_ref() => cursor = Some(next),
                _ => return Ok(works),
            }
        }
    }

    fn get_work(&mut self, id: i64) -> Result<Option<Work>> {
        self.api.get_opt(&format!("/works/{id}"))
    }

    fn create_work(&mut self, work: &WorkInput, copies: &[CopyInput]) -> Result<Work> {
        self.api
            .send_json("POST", "/works", &Self::work_body(work, copies), None)
    }

    fn update_work(&mut self, id: i64, work: &WorkInput, if_version: Option<i64>) -> Result<Work> {
        self.api.send_json(
            "PUT",
            &format!("/works/{id}"),
            &Self::work_body(work, &[]),
            if_version,
        )
    }

    fn delete_work(&mut self, id: i64) -> Result<()> {
        self.api.delete(&format!("/works/{id}"))
    }

    fn get_copy(&mut self, id: i64) -> Result<Option<Copy>> {
        self.api.get_opt(&format!("/copies/{id}"))
    }

    fn add_copy(&mut self, work_id: i64, copy: &CopyInput) -> Result<Copy> {
        self.api.send_json(
            "POST",
            &format!("/works/{work_id}/copies"),
            &copy.to_draft(),
            None,
        )
    }

    fn update_copy(&mut self, id: i64, copy: &CopyInput, if_version: Option<i64>) -> Result<Copy> {
        self.api.send_json(
            "PUT",
            &format!("/copies/{id}"),
            &copy.to_draft(),
            if_version,
        )
    }

    fn delete_copy(&mut self, id: i64) -> Result<()> {
        self.api.delete(&format!("/copies/{id}"))
    }

    fn add_photo(&mut self, copy_id: i64, image: &NewImage<'_>) -> Result<Photo> {
        let mut path = format!("/copies/{copy_id}/photos?");
        if let Some(name) = image.original_name {
            path.push_str(&format!("name={}&", encode(name)));
        }
        if let Some(alt) = image.alt_text {
            path.push_str(&format!("alt={}&", encode(alt)));
        }
        let response = self.upload(path.trim_end_matches(['?', '&']), image)?;
        response.json().map_err(StoreError::Backend)
    }

    fn get_photo(&mut self, id: i64) -> Result<Option<Photo>> {
        self.api.get_opt(&format!("/photos/{id}"))
    }

    fn photo_data(&mut self, id: i64) -> Result<Option<(Photo, Vec<u8>)>> {
        let Some(photo) = self.get_photo(id)? else {
            return Ok(None);
        };
        match self
            .api
            .request("GET", &format!("/photos/{id}/data"), None, None, None)
        {
            Ok(r) => Ok(Some((photo, r.body))),
            Err(StoreError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn set_photo_alt(&mut self, id: i64, alt_text: Option<&str>) -> Result<Photo> {
        self.api.send_json(
            "PATCH",
            &format!("/photos/{id}"),
            &json!({ "alt_text": alt_text }),
            None,
        )
    }

    fn delete_photo(&mut self, id: i64) -> Result<Photo> {
        let photo = self.get_photo(id)?.ok_or(StoreError::NotFound)?;
        self.api.delete(&format!("/photos/{id}"))?;
        Ok(photo)
    }

    fn add_cover(&mut self, work_id: i64, image: &NewImage<'_>, cover: &NewCover) -> Result<Cover> {
        let mut path = format!(
            "/works/{work_id}/covers?source={}&status={}",
            cover.source.key(),
            cover.status.key()
        );
        if let Some(generator) = &cover.generator {
            path.push_str(&format!("&generator={}", encode(generator)));
        }
        if let Some(photo) = cover.source_photo_id {
            path.push_str(&format!("&source_photo_id={photo}"));
        }
        let response = self.upload(&path, image)?;
        response.json().map_err(StoreError::Backend)
    }

    fn cover_data(&mut self, id: i64) -> Result<Option<(Cover, Vec<u8>)>> {
        let Some(cover) = self.api.get_opt::<Cover>(&format!("/covers/{id}"))? else {
            return Ok(None);
        };
        match self
            .api
            .request("GET", &format!("/covers/{id}/data"), None, None, None)
        {
            Ok(r) => Ok(Some((cover, r.body))),
            Err(StoreError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn set_cover_status(&mut self, id: i64, status: CoverStatus) -> Result<Cover> {
        self.api.send_json(
            "PATCH",
            &format!("/covers/{id}"),
            &json!({ "status": status.key() }),
            None,
        )
    }

    fn delete_cover(&mut self, id: i64) -> Result<Cover> {
        let cover: Cover = self.api.get(&format!("/covers/{id}"))?;
        self.api.delete(&format!("/covers/{id}"))?;
        Ok(cover)
    }

    fn restore_work(&mut self, _work: &Work) -> Result<Restored> {
        Err(StoreError::Unsupported(
            "restoring single works remotely; import a whole archive instead".into(),
        ))
    }

    fn clear(&mut self) -> Result<()> {
        Err(StoreError::Unsupported(
            "clearing a remote inventory; import with replace instead".into(),
        ))
    }

    fn import_archive(
        &mut self,
        archive: &mut dyn std::io::Read,
        replace: bool,
    ) -> Result<ImportReport> {
        let mut bytes = Vec::new();
        archive.read_to_end(&mut bytes)?;
        let mode = if replace { "replace" } else { "merge" };
        let response = self.api.request(
            "POST",
            &format!("/import?mode={mode}"),
            Some("application/x-tar"),
            Some(&bytes),
            None,
        )?;
        response.json().map_err(StoreError::Backend)
    }
}
