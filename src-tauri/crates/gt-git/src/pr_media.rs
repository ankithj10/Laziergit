//! Images in pull request descriptions. Loaded for one request at a time, through the same `gh` or `az`
//! sign-in as the inbox.

use crate::blobs::base64;
use crate::hosting::{CliError, Provider};
use crate::repo::Repo;
use gt_core::{AppError, AppResult, PrBody};
use serde_json::Value;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(45);
const MAX_IMAGE: u64 = 10 * 1024 * 1024;
/// The application id of Azure DevOps, which `az rest` needs to ask for the right token.
const AZURE_DEVOPS: &str = "499b84ac-1321-427f-aa17-267ca6975798";

fn az() -> &'static str {
    if cfg!(windows) {
        "az.cmd"
    } else {
        "az"
    }
}

fn failed(e: CliError) -> AppError {
    match e {
        CliError::Missing => AppError::Unknown("the command line tool was not found".into()),
        CliError::TimedOut => AppError::NetworkTimeout("loading from the host took too long".into()),
        CliError::Failed(msg) => AppError::Unknown(msg.chars().take(600).collect()),
    }
}

fn json(raw: &str) -> AppResult<Value> {
    serde_json::from_str(raw).map_err(|e| AppError::Unknown(format!("unexpected output: {e}")))
}

/// Whether `image` is an attachment in the Azure DevOps organization of `repo_url`. Anything else must not
/// be fetched: the request carries the user's sign-in, and the link comes from someone else's text. The
/// character set also keeps it harmless as an argument to `az.cmd`.
fn azure_attachment(repo_url: &str, image: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-._~/:%()".contains(c);
    if !image.chars().all(plain) || image.contains("..") {
        return false;
    }
    let repo = repo_url.to_ascii_lowercase();
    let Some((host, path)) = repo.strip_prefix("https://").and_then(|r| r.split_once('/')) else {
        return false;
    };
    let org = if host == "dev.azure.com" {
        path.split('/').next()
    } else {
        host.strip_suffix(".visualstudio.com")
    };
    let Some(org) = org.filter(|o| !o.is_empty()) else {
        return false;
    };
    let image = image.to_ascii_lowercase();
    let ours = image.starts_with(&format!("https://dev.azure.com/{org}/"))
        || image.starts_with(&format!("https://{org}.visualstudio.com/"));
    ours && image.contains("/_apis/") && image.contains("/attachments/")
}

/// The type by content: an attachment's name says nothing reliable, and SVG is left out.
fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// The addresses of GitHub-hosted images in a rendered description. For a private repository these are
/// signed links that work for a few minutes without a sign-in.
fn image_links(html: &str) -> Vec<String> {
    html.split("src=\"")
        .skip(1)
        .filter_map(|rest| rest.split_once('"'))
        .map(|(url, _)| url.replace("&amp;", "&"))
        .filter(|url| {
            url.strip_prefix("https://")
                .and_then(|r| r.split_once('/'))
                .is_some_and(|(host, _)| host.ends_with(".githubusercontent.com"))
        })
        .collect()
}

impl Repo {
    fn provider_of(&self, url: &str) -> AppResult<(Provider, String)> {
        // Refuses anything that is not a request page of one of this repository's remotes.
        let remote = self.pr_remote(url)?;
        let info = self
            .remote_links(&remote)
            .ok_or_else(|| AppError::InvalidArgument("unknown remote".into()))?;
        let provider =
            Provider::from_id(&info.provider).ok_or_else(|| AppError::InvalidArgument("unsupported host".into()))?;
        Ok((provider, info.repo_url))
    }

    /// The full description of one request, and on GitHub the links its images can be shown from.
    pub fn pr_body(&self, number: u32, url: &str) -> AppResult<PrBody> {
        match self.provider_of(url)?.0 {
            Provider::Azure => {
                // The list cuts descriptions short, which can cut an image link in half.
                let id = number.to_string();
                let args = [
                    "repos",
                    "pr",
                    "show",
                    "--id",
                    id.as_str(),
                    "--detect",
                    "true",
                    "--output",
                    "json",
                ];
                let v = json(&self.run_cli_checked(az(), &args, TIMEOUT).map_err(failed)?)?;
                Ok(PrBody {
                    description: v["description"].as_str().unwrap_or_default().to_string(),
                    image_links: Vec::new(),
                })
            }
            Provider::GitHub => {
                // `pr_remote` has checked the shape: https://host/owner/name/pull/number
                let parts: Vec<&str> = url.split('/').collect();
                let [_, _, host, owner, name, _, n] = parts[..] else {
                    return Err(AppError::InvalidArgument("not a pull request page".into()));
                };
                let path = format!("repos/{owner}/{name}/pulls/{n}");
                let args = [
                    "api",
                    "--hostname",
                    host,
                    path.as_str(),
                    "-H",
                    "Accept: application/vnd.github.full+json",
                ];
                let v = json(&self.run_cli_checked("gh", &args, TIMEOUT).map_err(failed)?)?;
                Ok(PrBody {
                    description: v["body"].as_str().unwrap_or_default().to_string(),
                    image_links: image_links(v["body_html"].as_str().unwrap_or_default()),
                })
            }
            _ => Err(AppError::InvalidArgument("unsupported host".into())),
        }
    }

    /// One Azure DevOps attachment of the request at `url`, as a `data:` URL.
    pub fn pr_image(&self, url: &str, image: &str) -> AppResult<String> {
        let (provider, repo_url) = self.provider_of(url)?;
        if provider != Provider::Azure || !azure_attachment(&repo_url, image) {
            return Err(AppError::InvalidArgument(
                "not an attachment of this Azure DevOps organization".into(),
            ));
        }
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).map_err(|e| AppError::Unknown(e.to_string()))?;
        let file = std::env::temp_dir().join(format!("lazier-git-image-{:x}", u64::from_le_bytes(random)));
        let out = file.to_string_lossy().into_owned();
        let args = [
            "rest",
            "--method",
            "get",
            "--resource",
            AZURE_DEVOPS,
            "--url",
            image,
            "--output-file",
            out.as_str(),
        ];
        let result = self
            .run_cli_checked(az(), &args, TIMEOUT)
            .map_err(failed)
            .and_then(|_| {
                let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
                if size == 0 || size > MAX_IMAGE {
                    return Err(AppError::Unknown("the image is empty or larger than 10 MB".into()));
                }
                let bytes = std::fs::read(&file).map_err(|e| AppError::Unknown(e.to_string()))?;
                let mime =
                    image_mime(&bytes).ok_or_else(|| AppError::Unknown("the attachment is not an image".into()))?;
                Ok(format!("data:{mime};base64,{}", base64(&bytes)))
            });
        let _ = std::fs::remove_file(&file);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_attachments_of_the_same_organization_are_fetched() {
        let repo = "https://dev.azure.com/Org/Proj/_git/repo";
        let ok =
            "https://dev.azure.com/org/Proj/_apis/git/repositories/ab-1/pullRequests/3/attachments/image%20(2).png";
        assert!(azure_attachment(repo, ok));
        assert!(azure_attachment("https://org.visualstudio.com/p/_git/r", ok));
        for bad in [
            "https://dev.azure.com/other/p/_apis/x/attachments/a.png",
            "https://evil.example/org/_apis/x/attachments/a.png",
            "https://dev.azure.com/org/_apis/x/attachments/a.png&calc",
            "https://dev.azure.com/org/../other/_apis/x/attachments/a.png",
            "https://dev.azure.com/org/p/_apis/projects",
        ] {
            assert!(!azure_attachment(repo, bad), "{bad}");
        }
    }

    #[test]
    fn images_are_recognized_by_content() {
        assert_eq!(image_mime(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(image_mime(b"<svg></svg>"), None);
    }

    #[test]
    fn github_image_links_are_taken_from_the_rendered_body() {
        let html = r#"<img src="https://private-user-images.githubusercontent.com/1/2-abc.png?jwt=x&amp;y=1"><img src="https://evil.example/a.png">"#;
        assert_eq!(
            image_links(html),
            ["https://private-user-images.githubusercontent.com/1/2-abc.png?jwt=x&y=1"]
        );
    }
}
