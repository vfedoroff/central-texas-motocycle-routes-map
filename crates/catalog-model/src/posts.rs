use crate::{
    BlogPost, Catalog, Diagnostic, ObjectKind, Photo, PostKind, Severity,
    validation::has_path_escape,
};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

fn post_error(code: &str, file: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        code: code.into(),
        severity: Severity::Error,
        key: None,
        file: file.into(),
        json_pointer: None,
        coordinate_range: None,
        edge_id: None,
        message: message.into(),
    }
}

fn unquote(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_inline_list(raw: &str) -> Option<Vec<String>> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return None;
    }
    let inner = trimmed[1..trimmed.len() - 1].trim();
    if inner.is_empty() {
        return Some(Vec::new());
    }
    Some(
        inner
            .split(',')
            .map(unquote)
            .filter(|s| !s.is_empty())
            .collect(),
    )
}

fn parse_bool(raw: &str, file: &str, field: &str, errors: &mut Vec<Diagnostic>) -> bool {
    match unquote(raw).to_ascii_lowercase().as_str() {
        "true" => true,
        "false" => false,
        other => {
            errors.push(post_error(
                "invalid_post_frontmatter",
                file,
                format!("expected boolean for '{field}', got '{other}'"),
            ));
            false
        }
    }
}

fn is_valid_kebab_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn is_valid_yyyy_mm_dd(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

#[derive(Default)]
struct FrontmatterBuilder {
    schema_version: Option<u32>,
    id: Option<String>,
    kind: Option<PostKind>,
    title: Option<String>,
    summary: Option<String>,
    author: Option<String>,
    published_on: Option<String>,
    updated_on: Option<String>,
    pinned: bool,
    expires_on: Option<String>,
    draft: bool,
    cover_path: Option<String>,
    cover_alt: Option<String>,
    cover_credit: Option<String>,
    cover_rights: Option<String>,
    has_cover_photo: bool,
    related_routes: Vec<String>,
    related_places: Vec<String>,
    tags: Vec<String>,
}

enum ActiveBlock {
    None,
    List(&'static str),
    CoverPhoto,
}

fn split_frontmatter<'a>(
    raw: &'a str,
    file: &str,
    errors: &mut Vec<Diagnostic>,
) -> Option<(&'a str, &'a str)> {
    let normalized = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut lines = normalized.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim() != "---" {
        errors.push(post_error(
            "missing_post_frontmatter",
            file,
            "post must begin with YAML frontmatter delimited by '---'",
        ));
        return None;
    }
    let start_offset = first.len();
    let rest = &normalized[start_offset..];
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim() == "---" {
            let fm = &rest[..offset];
            let body = &rest[offset + line.len()..];
            return Some((fm, body));
        }
        offset += line.len();
    }
    errors.push(post_error(
        "unterminated_post_frontmatter",
        file,
        "post frontmatter is missing closing '---'",
    ));
    None
}

fn parse_post_file(path: &Path, display: &str, errors: &mut Vec<Diagnostic>) -> Option<BlogPost> {
    let raw = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(err) => {
            errors.push(post_error("unreadable_post", display, err.to_string()));
            return None;
        }
    };

    let (fm_text, body_raw) = split_frontmatter(&raw, display, errors)?;
    let mut builder = FrontmatterBuilder::default();
    let mut active = ActiveBlock::None;
    let initial_err_count = errors.len();

    for raw_line in fm_text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let is_indented = raw_line.starts_with(' ') || raw_line.starts_with('\t');
        if is_indented {
            match active {
                ActiveBlock::List(target) => {
                    let Some(item_raw) = trimmed.strip_prefix('-') else {
                        errors.push(post_error(
                            "invalid_post_frontmatter",
                            display,
                            format!("expected list item starting with '-' under '{target}'"),
                        ));
                        continue;
                    };
                    let val = unquote(item_raw);
                    if !val.is_empty() {
                        match target {
                            "related_routes" => builder.related_routes.push(val),
                            "related_places" => builder.related_places.push(val),
                            "tags" => builder.tags.push(val),
                            _ => {}
                        }
                    }
                    continue;
                }
                ActiveBlock::CoverPhoto => {
                    let Some((k, v)) = trimmed.split_once(':') else {
                        errors.push(post_error(
                            "invalid_post_frontmatter",
                            display,
                            format!("invalid cover_photo line '{trimmed}'"),
                        ));
                        continue;
                    };
                    let val = unquote(v);
                    match k.trim() {
                        "path" => builder.cover_path = Some(val),
                        "alt" => builder.cover_alt = Some(val),
                        "credit" => builder.cover_credit = Some(val),
                        "rights" => builder.cover_rights = Some(val),
                        unknown => errors.push(post_error(
                            "unknown_post_field",
                            display,
                            format!("unknown cover_photo field '{unknown}'"),
                        )),
                    }
                    continue;
                }
                ActiveBlock::None => {
                    errors.push(post_error(
                        "invalid_post_frontmatter",
                        display,
                        format!("unexpected indentation on line '{trimmed}'"),
                    ));
                    continue;
                }
            }
        }

        active = ActiveBlock::None;
        let Some((key_raw, val_raw)) = trimmed.split_once(':') else {
            errors.push(post_error(
                "invalid_post_frontmatter",
                display,
                format!("expected 'key: value' on line '{trimmed}'"),
            ));
            continue;
        };
        let key = key_raw.trim();
        let val = val_raw.trim();

        match key {
            "schema_version" => match unquote(val).parse::<u32>() {
                Ok(v) => builder.schema_version = Some(v),
                Err(_) => errors.push(post_error(
                    "invalid_post_frontmatter",
                    display,
                    format!("invalid schema_version '{val}'"),
                )),
            },
            "id" => builder.id = Some(unquote(val)),
            "kind" => match unquote(val).as_str() {
                "announcement" => builder.kind = Some(PostKind::Announcement),
                "story" => builder.kind = Some(PostKind::Story),
                other => errors.push(post_error(
                    "invalid_post_kind",
                    display,
                    format!("kind must be 'announcement' or 'story', got '{other}'"),
                )),
            },
            "title" => builder.title = Some(unquote(val)),
            "summary" => builder.summary = Some(unquote(val)),
            "author" => {
                let u = unquote(val);
                if !u.is_empty() && u != "null" && u != "~" {
                    builder.author = Some(u);
                }
            }
            "published_on" => builder.published_on = Some(unquote(val)),
            "updated_on" => {
                let u = unquote(val);
                if !u.is_empty() && u != "null" && u != "~" {
                    builder.updated_on = Some(u);
                }
            }
            "pinned" => builder.pinned = parse_bool(val, display, "pinned", errors),
            "expires_on" => {
                let u = unquote(val);
                if !u.is_empty() && u != "null" && u != "~" {
                    builder.expires_on = Some(u);
                }
            }
            "draft" => builder.draft = parse_bool(val, display, "draft", errors),
            "cover_photo" => {
                if val.is_empty() {
                    builder.has_cover_photo = true;
                    active = ActiveBlock::CoverPhoto;
                } else if val != "null" && val != "~" {
                    errors.push(post_error(
                        "invalid_post_frontmatter",
                        display,
                        "cover_photo must be an indented object or omitted",
                    ));
                }
            }
            "related_routes" => {
                if val.is_empty() {
                    active = ActiveBlock::List("related_routes");
                } else if let Some(items) = parse_inline_list(val) {
                    builder.related_routes = items;
                } else {
                    errors.push(post_error(
                        "invalid_post_frontmatter",
                        display,
                        "related_routes must be a list",
                    ));
                }
            }
            "related_places" => {
                if val.is_empty() {
                    active = ActiveBlock::List("related_places");
                } else if let Some(items) = parse_inline_list(val) {
                    builder.related_places = items;
                } else {
                    errors.push(post_error(
                        "invalid_post_frontmatter",
                        display,
                        "related_places must be a list",
                    ));
                }
            }
            "tags" => {
                if val.is_empty() {
                    active = ActiveBlock::List("tags");
                } else if let Some(items) = parse_inline_list(val) {
                    builder.tags = items;
                } else {
                    errors.push(post_error(
                        "invalid_post_frontmatter",
                        display,
                        "tags must be a list",
                    ));
                }
            }
            unknown => errors.push(post_error(
                "unknown_post_field",
                display,
                format!("unknown frontmatter field '{unknown}'"),
            )),
        }
    }

    let Some(schema_version) = builder.schema_version else {
        errors.push(post_error(
            "missing_post_field",
            display,
            "missing required 'schema_version'",
        ));
        return None;
    };
    let Some(id) = builder.id else {
        errors.push(post_error(
            "missing_post_field",
            display,
            "missing required 'id'",
        ));
        return None;
    };
    let Some(kind) = builder.kind else {
        errors.push(post_error(
            "missing_post_field",
            display,
            "missing required 'kind'",
        ));
        return None;
    };
    let Some(title) = builder.title else {
        errors.push(post_error(
            "missing_post_field",
            display,
            "missing required 'title'",
        ));
        return None;
    };
    let Some(summary) = builder.summary else {
        errors.push(post_error(
            "missing_post_field",
            display,
            "missing required 'summary'",
        ));
        return None;
    };
    let Some(published_on) = builder.published_on else {
        errors.push(post_error(
            "missing_post_field",
            display,
            "missing required 'published_on'",
        ));
        return None;
    };

    let cover_photo = if builder.has_cover_photo {
        match (
            builder.cover_path,
            builder.cover_alt,
            builder.cover_credit,
            builder.cover_rights,
        ) {
            (Some(path), Some(alt), Some(credit), Some(rights)) => Some(Photo {
                path,
                alt,
                credit,
                rights,
            }),
            _ => {
                errors.push(post_error(
                    "invalid_cover_photo",
                    display,
                    "cover_photo requires path, alt, credit, and rights",
                ));
                None
            }
        }
    } else {
        None
    };

    if errors.len() > initial_err_count {
        return None;
    }

    Some(BlogPost {
        schema_version,
        id,
        source_path: display.to_string(),
        kind,
        title,
        summary,
        author: builder.author,
        published_on,
        updated_on: builder.updated_on,
        pinned: builder.pinned,
        expires_on: builder.expires_on,
        draft: builder.draft,
        cover_photo,
        related_routes: builder.related_routes,
        related_places: builder.related_places,
        tags: builder.tags,
        body_markdown: body_raw.trim().to_string(),
    })
}

pub fn load_posts(root: &Path) -> Result<Vec<BlogPost>, Vec<Diagnostic>> {
    let dir = root.join("content/posts");
    if !dir.exists() {
        return Ok(Vec::new());
    }

    let mut files: Vec<PathBuf> = Vec::new();
    let mut errors = Vec::new();

    match fs::read_dir(&dir) {
        Ok(entries) => {
            for entry in entries {
                match entry {
                    Ok(entry) => {
                        let path = entry.path();
                        if path.extension().is_some_and(|s| s == "md") && path.is_file() {
                            files.push(path);
                        } else {
                            let display = path
                                .strip_prefix(root)
                                .unwrap_or(&path)
                                .to_string_lossy()
                                .replace('\\', "/");
                            errors.push(post_error(
                                "unknown_post_file",
                                &display,
                                "expected a Markdown (.md) post file",
                            ));
                        }
                    }
                    Err(err) => errors.push(post_error(
                        "unreadable_directory",
                        "content/posts",
                        err.to_string(),
                    )),
                }
            }
        }
        Err(err) => {
            errors.push(post_error(
                "unreadable_directory",
                "content/posts",
                err.to_string(),
            ));
            return Err(errors);
        }
    }

    files.sort();
    let mut posts = Vec::new();
    for path in files {
        let display = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if let Some(post) = parse_post_file(&path, &display, &mut errors) {
            posts.push(post);
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    // Deterministic ordering: newest published_on first, then id ascending
    posts.sort_by(|a, b| {
        b.published_on
            .cmp(&a.published_on)
            .then_with(|| a.id.cmp(&b.id))
    });

    Ok(posts)
}

pub fn validate_posts(posts: &[BlogPost], catalog: &Catalog, root: &Path) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let mut seen_ids = HashSet::new();

    let route_ids: HashSet<&str> = catalog
        .objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Route)
        .map(|o| o.key.id.as_str())
        .collect();
    let place_ids: HashSet<&str> = catalog
        .objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Place)
        .map(|o| o.key.id.as_str())
        .collect();

    for post in posts {
        if post.schema_version != 1 {
            diagnostics.push(post_error(
                "unsupported_post_schema",
                &post.source_path,
                format!("schema_version must be 1, got {}", post.schema_version),
            ));
        }

        if !is_valid_kebab_id(&post.id) {
            diagnostics.push(post_error(
                "invalid_post_id",
                &post.source_path,
                format!("post id '{}' must be kebab-case ASCII", post.id),
            ));
        }

        if !seen_ids.insert(post.id.as_str()) {
            diagnostics.push(post_error(
                "duplicate_post_id",
                &post.source_path,
                format!("duplicate post id '{}'", post.id),
            ));
        }

        if !post.source_path.is_empty() {
            let path = Path::new(&post.source_path);
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                && stem != post.id
            {
                diagnostics.push(post_error(
                    "filename_id_mismatch",
                    &post.source_path,
                    format!("filename stem '{}' does not match id '{}'", stem, post.id),
                ));
            }
        }

        if post.title.trim().is_empty() {
            diagnostics.push(post_error(
                "empty_post_title",
                &post.source_path,
                "post title must not be empty",
            ));
        }

        if post.summary.trim().is_empty() {
            diagnostics.push(post_error(
                "empty_post_summary",
                &post.source_path,
                "post summary must not be empty",
            ));
        }

        if post.body_markdown.trim().is_empty() {
            diagnostics.push(post_error(
                "empty_post_body",
                &post.source_path,
                "post body markdown must not be empty",
            ));
        }

        if !is_valid_yyyy_mm_dd(&post.published_on) {
            diagnostics.push(post_error(
                "invalid_post_date",
                &post.source_path,
                format!("published_on '{}' must be YYYY-MM-DD", post.published_on),
            ));
        }

        if let Some(ref updated) = post.updated_on
            && !is_valid_yyyy_mm_dd(updated)
        {
            diagnostics.push(post_error(
                "invalid_post_date",
                &post.source_path,
                format!("updated_on '{}' must be YYYY-MM-DD", updated),
            ));
        }

        if let Some(ref expires) = post.expires_on
            && !is_valid_yyyy_mm_dd(expires)
        {
            diagnostics.push(post_error(
                "invalid_post_date",
                &post.source_path,
                format!("expires_on '{}' must be YYYY-MM-DD", expires),
            ));
        }

        for rid in &post.related_routes {
            if !route_ids.contains(rid.as_str()) {
                diagnostics.push(post_error(
                    "unknown_related_route",
                    &post.source_path,
                    format!("related route '{}' does not exist in catalog", rid),
                ));
            }
        }

        for pid in &post.related_places {
            if !place_ids.contains(pid.as_str()) {
                diagnostics.push(post_error(
                    "unknown_related_place",
                    &post.source_path,
                    format!("related place '{}' does not exist in catalog", pid),
                ));
            }
        }

        if let Some(ref photo) = post.cover_photo {
            if has_path_escape(&photo.path) {
                diagnostics.push(post_error(
                    "path_traversal",
                    &post.source_path,
                    format!("cover_photo path escapes root: '{}'", photo.path),
                ));
            } else if !root.join(&photo.path).is_file() {
                diagnostics.push(post_error(
                    "missing_cover_photo",
                    &post.source_path,
                    format!("cover_photo file does not exist: '{}'", photo.path),
                ));
            }
        }
    }

    diagnostics
}
