//! Jinja templating for post output
//!
//! This module provides the templating infrastructure for formatting Tumblr posts.
//! Users can provide custom Jinja templates or use the built-in default.

use crabrave::PostId;
use crabrave::handlers::blog::{Note, Post, PostState, TrailItem};
use crabrave::npf::{
    AudioBlock, ContentBlock, ImageBlock, InlineFormat, LinkBlock, PaywallBlock, PollBlock,
    TextBlock, TextSubtype, VideoBlock,
};
use minijinja::{AutoEscape, Environment, Value, context};

use crate::notes::PostNotes;

/// Default HTML template for rendering posts
pub const DEFAULT_TEMPLATE: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <title>{{ post.blog_name }} - {{ post.id }}</title>
  <style>
    body { font-family: system-ui, sans-serif; max-width: 650px; margin: 2rem auto; padding: 0 1rem; line-height: 1.6; color: #333; }
    .meta { color: #666; font-size: 0.9rem; margin-bottom: 1rem; }
    .meta a { color: #0066cc; text-decoration: none; }
    .meta a:hover { text-decoration: underline; }
    .tags { margin-top: 1rem; }
    .tag { display: inline-block; background: #f0f0f0; padding: 0.2rem 0.5rem; margin: 0.2rem; border-radius: 3px; font-size: 0.85rem; color: #555; }
    .content-block { margin: 1rem 0; }
    .content-block img { max-width: 100%; height: auto; display: block; }
    .content-block.heading1 { font-size: 1.5rem; font-weight: bold; }
    .content-block.heading2 { font-size: 1.25rem; font-weight: bold; }
    .content-block.quote { border-left: 3px solid #ccc; padding-left: 1rem; font-style: italic; color: #555; }
    .content-block.indented { margin-left: 2rem; }
    .content-block.chat { font-family: monospace; background: #f5f5f5; padding: 0.5rem; }
    .trail { margin-bottom: 1.5rem; }
    .trail-item { border-left: 3px solid #ddd; padding-left: 1rem; margin: 1rem 0; }
    .trail-author { font-weight: bold; margin-bottom: 0.5rem; color: #0066cc; }
    .video-embed, .audio-embed { margin: 1rem 0; }
    .video-embed video { max-width: 100%; }
    .audio-info { margin-bottom: 0.5rem; }
    .audio-title { font-weight: bold; }
    .audio-artist { color: #666; }
    .link-block { border: 1px solid #ddd; padding: 1rem; border-radius: 4px; background: #fafafa; }
    .link-block a { font-weight: bold; color: #0066cc; text-decoration: none; }
    .link-block a:hover { text-decoration: underline; }
    .link-block p { margin: 0.5rem 0 0 0; color: #666; }
    .poll { border: 1px solid #ddd; padding: 1rem; border-radius: 4px; background: #fafafa; }
    .poll-question { font-weight: bold; margin-bottom: 0.75rem; }
    .poll-answers { list-style: none; padding: 0; margin: 0; }
    .poll-answers li { background: #e9e9e9; padding: 0.5rem 0.75rem; margin: 0.3rem 0; border-radius: 3px; }
    .poll-meta { font-size: 0.85rem; color: #888; margin-top: 0.5rem; }
    .unsupported-block { color: #999; font-style: italic; }
    figure { margin: 1rem 0; }
    figcaption { font-size: 0.9rem; color: #666; margin-top: 0.5rem; }
    .post-nav { display: flex; justify-content: space-between; margin-top: 2rem; padding-top: 1rem; border-top: 1px solid #ddd; }
    .post-nav a { color: #0066cc; text-decoration: none; }
    .post-nav a:hover { text-decoration: underline; }
    .post-nav:not(:has(a)) { display: none; }
    .notes { margin-top: 1.5rem; border-top: 1px solid #ddd; padding-top: 1rem; }
    .notes summary { cursor: pointer; color: #666; }
    .notes-list { list-style: none; padding: 0; margin: 0.5rem 0 0 0; font-size: 0.9rem; }
    .notes-list li { padding: 0.25rem 0; border-bottom: 1px solid #f0f0f0; }
    .notes-list a { color: #0066cc; text-decoration: none; }
    .notes-list a:hover { text-decoration: underline; }
    .note-reply { color: #333; }
    .note-tags { color: #888; }
    .note-date { color: #aaa; font-size: 0.8rem; }
  </style>
</head>
<body>
  <article>
    <header class="meta">
      <a href="{{ post.post_url | safe_url }}">{{ post.blog_name }}</a>
      {%- if post.date %} &middot; {{ post.date }}{% endif %}
      {%- if post.note_count %} &middot; {{ post.note_count }} notes{% endif %}
    </header>

    {%- if post.trail %}
    <div class="trail">
      {%- for item in post.trail %}
      <div class="trail-item">
        {%- if item.blog and item.blog.name %}
        <div class="trail-author">{{ item.blog.name }}</div>
        {%- endif %}
        {%- for block in item.content %}
        {{ render_block(block) }}
        {%- endfor %}
      </div>
      {%- endfor %}
    </div>
    {%- endif %}

    <div class="content">
      {%- for block in post.content %}
      {{ render_block(block) }}
      {%- endfor %}
    </div>

    {%- if post.tags %}
    <div class="tags">
      {%- for tag in post.tags %}
      <span class="tag">#{{ tag }}</span>
      {%- endfor %}
    </div>
    {%- endif %}

    {%- if notes and (notes.notes or notes.rollup_notes) %}
    <details class="notes">
      <summary>{{ notes.total }} notes{% if (notes.notes | length) < notes.total %} ({{ notes.notes | length }} archived){% endif %}</summary>
      <ol class="notes-list">
        {%- for note in notes.notes %}
        <li class="note {{ note.note_type }}">
          {%- if note.blog_url %}<a href="{{ note.blog_url | safe_url }}">{{ note.blog_name }}</a>{%- else %}{{ note.blog_name }}{%- endif %}
          {%- if note.note_type == "like" %} liked this
          {%- elif note.note_type == "reblog" %} reblogged this{% if note.reblog_parent_blog_name %} from {{ note.reblog_parent_blog_name }}{% endif %}
          {%- elif note.note_type == "reply" %} replied: <span class="note-reply">{{ note.reply_text }}</span>
          {%- elif note.note_type == "posted" %} posted this
          {%- else %} {{ note.note_type }}
          {%- endif %}
          {%- if note.added_text %}: <span class="note-reply">{{ note.added_text }}</span>{% endif %}
          {%- if note.tags %} <span class="note-tags">{% for tag in note.tags %}#{{ tag }} {% endfor %}</span>{% endif %}
          {%- if note.date %} <span class="note-date">&middot; {{ note.date }}</span>{% endif %}
        </li>
        {%- endfor %}
        {%- for group in notes.rollup_notes %}
        {%- for note in group.notes %}
        <li class="note rollup">
          {%- if note.blog_url %}<a href="{{ note.blog_url | safe_url }}">{{ note.blog_name }}</a>{%- else %}{{ note.blog_name }}{%- endif %}
          {{ note.note_type }}
          {%- if note.date %} <span class="note-date">&middot; {{ note.date }}</span>{% endif %}
        </li>
        {%- endfor %}
        {%- if group.total_notes > (group.notes | length) %}
        <li class="note rollup">&hellip; {{ group.total_notes - (group.notes | length) }} more collapsed notes</li>
        {%- endif %}
        {%- endfor %}
      </ol>
    </details>
    {%- endif %}
  </article>
  <nav class="post-nav">
    {%- if newer_href %}<a href="{{ newer_href }}">&larr; Newer</a>{%- else %}<span></span>{%- endif %}
    <!-- ARCHIVR:OLDER_NAV -->
  </nav>
</body>
</html>
"##;

/// HTML comment placeholder inserted by the template, replaced after the next post is known
pub const OLDER_NAV_PLACEHOLDER: &str = "<!-- ARCHIVR:OLDER_NAV -->";

/// Builds the HTML for an "Older" navigation link, to be substituted for [`OLDER_NAV_PLACEHOLDER`].
pub fn build_older_nav_link(href: &str) -> String {
    format!(
        r#"<a href="{href}">Older &rarr;</a>"#,
        href = html_escape(href)
    )
}

/// Renders NPF text together with its inline formatting ranges into escaped HTML.
///
/// NPF `start`/`end` indices count UTF-16 code units (Tumblr treats the text as a
/// JS-style string), so the text is sliced in UTF-16 space to stay correct across
/// multi-byte characters and emoji. The text is split at every range boundary and
/// each segment is wrapped in all formats covering it, which produces well-formed
/// nesting even when the source ranges overlap.
fn render_formatted_text(text: &str, formatting: &[InlineFormat]) -> String {
    if formatting.is_empty() {
        return html_escape(text);
    }

    let units: Vec<u16> = text.encode_utf16().collect();
    let len = units.len();

    // A range boundary landing between the halves of a surrogate pair would
    // split a code point and render U+FFFD; snap such boundaries back onto
    // the pair's start. The snapped ranges drive both the segment boundaries
    // and the coverage test below, so the two always agree on which side of
    // the pair a format ends.
    let snap = |i: usize| {
        let i = i.min(len);
        if i > 0
            && i < len
            && (0xDC00..0xE000).contains(&units[i])
            && (0xD800..0xDC00).contains(&units[i - 1])
        {
            i - 1
        } else {
            i
        }
    };
    let ranges: Vec<(usize, usize, &InlineFormat)> = formatting
        .iter()
        .filter(|f| f.start < f.end)
        .map(|f| (snap(f.start), snap(f.end), f))
        .filter(|(start, end, _)| start < end)
        .collect();

    let mut boundaries: Vec<usize> = vec![0, len];
    for (start, end, _) in &ranges {
        boundaries.push(*start);
        boundaries.push(*end);
    }
    boundaries.sort_unstable();
    boundaries.dedup();

    let mut html = String::new();
    for window in boundaries.windows(2) {
        let (seg_start, seg_end) = (window[0], window[1]);
        if seg_start >= seg_end {
            continue;
        }

        let tags: Vec<(String, &'static str)> = ranges
            .iter()
            .filter(|(start, end, _)| *start <= seg_start && *end >= seg_end)
            .filter_map(|(_, _, f)| format_tags(f))
            .collect();

        for (open, _) in &tags {
            html.push_str(open);
        }
        html.push_str(&html_escape(&String::from_utf16_lossy(
            &units[seg_start..seg_end],
        )));
        for (_, close) in tags.iter().rev() {
            html.push_str(close);
        }
    }
    html
}

/// Maps an NPF inline format to its opening and closing HTML tags, or `None` for
/// format types we don't render.
fn format_tags(f: &InlineFormat) -> Option<(String, &'static str)> {
    match f.format_type.as_str() {
        "bold" => Some(("<strong>".to_owned(), "</strong>")),
        "italic" => Some(("<em>".to_owned(), "</em>")),
        "strikethrough" => Some(("<s>".to_owned(), "</s>")),
        "small" => Some(("<small>".to_owned(), "</small>")),
        "link" => {
            let url = html_escape(&sanitize_url(f.url.as_deref().unwrap_or("")));
            Some((format!(r#"<a href="{url}">"#), "</a>"))
        }
        "mention" => {
            let url = html_escape(&sanitize_url(
                f.blog.as_ref().and_then(|b| b.url.as_deref()).unwrap_or(""),
            ));
            Some((format!(r#"<a href="{url}" class="mention">"#), "</a>"))
        }
        "color" => {
            let hex = f.hex.as_deref().unwrap_or("");
            // Only well-formed hex colors are allowed into the style attribute.
            is_hex_color(hex).then(|| (format!(r#"<span style="color:{hex}">"#), "</span>"))
        }
        _ => None,
    }
}

/// Returns a URL safe to place in an `href`, neutralizing dangerous schemes
/// (`javascript:`, `data:`, etc.) that escaping alone does not stop.
///
/// Characters browsers ignore when resolving a scheme (whitespace, control chars)
/// are stripped before the check so `java\tscript:` can't slip through. A scheme
/// not on the allowlist is replaced with `#`; relative URLs are left intact.
fn sanitize_url(url: &str) -> String {
    let probe: String = url
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect::<String>()
        .to_ascii_lowercase();

    if let Some(colon) = probe.find(':') {
        // A '/', '?' or '#' before the colon means it's part of the path, not a scheme.
        let has_scheme = !probe[..colon].contains(['/', '?', '#']);
        if has_scheme {
            const SAFE_SCHEMES: [&str; 4] = ["http", "https", "mailto", "ftp"];
            if !SAFE_SCHEMES.contains(&&probe[..colon]) {
                return "#".to_owned();
            }
        }
    }

    url.to_owned()
}

/// Returns `true` if `s` is a `#rgb` or `#rrggbb` hex color, so it can be placed
/// in a `style` attribute without risking CSS injection.
fn is_hex_color(s: &str) -> bool {
    match s.strip_prefix('#') {
        Some(rest) => {
            (rest.len() == 3 || rest.len() == 6) && rest.bytes().all(|b| b.is_ascii_hexdigit())
        }
        None => false,
    }
}

/// Escapes a string for safe inclusion in HTML text and double-quoted attributes.
///
/// NPF text/link/poll fields are plain text, so they must be escaped before being
/// interpolated into the HTML we build by hand (minijinja's auto-escaping only
/// covers `{{ ... }}` template expressions, not strings assembled in Rust).
pub(crate) fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// A post's state as Tumblr's responses spell it. `PostState::as_str` gives the
/// spelling that requests take, `queue`, but templates and `archive.db` see
/// `queued`.
pub(crate) fn response_state(state: &PostState) -> &str {
    match state {
        PostState::Queue => "queued",
        other => other.as_str(),
    }
}

/// Converts a Post to a minijinja Value for template rendering.
///
/// With `no_embeds`, provider embed HTML is stripped here — before any
/// template sees the value — so both the default renderer and custom
/// templates fall back to plain links.
fn post_to_value(post: &Post, no_embeds: bool) -> Value {
    // Convert content blocks to a serializable format
    let content: Vec<Value> = post
        .content
        .iter()
        .map(|b| content_block_to_value(b, no_embeds))
        .collect();
    let trail: Vec<Value> = post
        .trail
        .iter()
        .map(|t| trail_item_to_value(t, no_embeds))
        .collect();
    let tags: Vec<Value> = post.tags.iter().map(|t| Value::from(t.as_str())).collect();

    context! {
        id => post.id.as_str(),
        blog_name => &post.blog_name,
        post_url => &post.post_url,
        post_type => post.post_type.as_str(),
        original_type => &post.original_type,
        timestamp => post.timestamp,
        date => &post.date,
        content => content,
        trail => trail,
        tags => tags,
        summary => &post.summary,
        note_count => post.note_count,
        slug => &post.slug,
        short_url => &post.short_url,
        reblog_key => &post.reblog_key,
        state => post.state.as_ref().map(response_state),
        reblogged_from_name => &post.reblogged_from_name,
        reblogged_from_url => &post.reblogged_from_url,
        reblogged_root_name => &post.reblogged_root_name,
        reblogged_root_url => &post.reblogged_root_url,
        liked => post.liked.unwrap_or_default(),
        followed => post.followed.unwrap_or_default(),
    }
}

/// Converts a ContentBlock to a minijinja Value
fn content_block_to_value(block: &ContentBlock, no_embeds: bool) -> Value {
    match block {
        ContentBlock::Text(TextBlock {
            text,
            subtype,
            formatting,
            indent_level,
            ..
        }) => {
            let formatting = formatting.as_deref().unwrap_or(&[]);
            context! {
                type => "text",
                text => text,
                // Pre-rendered, formatting-aware HTML (already escaped + wrapped).
                text_html => render_formatted_text(text, formatting),
                subtype => subtype.as_ref().map(TextSubtype::as_str),
                indent_level => indent_level,
            }
        }
        ContentBlock::Image(ImageBlock {
            media,
            alt_text,
            caption,
            ..
        }) => {
            let Some(m) = media
                .iter()
                .find(|obj| matches!(obj.has_original_dimensions, Some(true)))
                .or_else(|| media.first())
            else {
                return context! {};
            };

            let media_values = vec![context! {
                url => &m.url,
                width => m.width,
                height => m.height,
                media_type => &m.media_type,
            }];
            context! {
                type => "image",
                media => media_values,
                alt_text => alt_text,
                caption => caption,
            }
        }
        ContentBlock::Video(VideoBlock {
            media,
            url,
            provider,
            embed_html,
            duration,
            ..
        }) => {
            // Wrap in a list so the renderer's list-indexing logic finds it,
            // matching how audio media is emitted.
            let media_values: Vec<Value> = media
                .as_ref()
                .map(|m| {
                    vec![context! {
                        url => &m.url,
                        width => m.width,
                        height => m.height,
                        media_type => &m.media_type,
                    }]
                })
                .unwrap_or_default();
            context! {
                type => "video",
                media => media_values,
                url => url,
                provider => provider,
                embed_html => if no_embeds { &None } else { embed_html },
                duration => duration,
            }
        }
        ContentBlock::Audio(AudioBlock {
            media,
            url,
            provider,
            artist,
            album,
            title,
            embed_html,
            ..
        }) => {
            // Wrap in a list so the renderer's list-indexing logic finds it,
            // matching how video media is emitted.
            let media_values: Vec<Value> = media
                .as_ref()
                .map(|m| {
                    vec![context! {
                        url => &m.url,
                        media_type => &m.media_type,
                    }]
                })
                .unwrap_or_default();
            context! {
                type => "audio",
                media => media_values,
                url => url,
                provider => provider,
                artist => artist,
                album => album,
                title => title,
                embed_html => if no_embeds { &None } else { embed_html },
            }
        }
        ContentBlock::Link(LinkBlock {
            url,
            title,
            description,
            ..
        }) => {
            context! {
                type => "link",
                url => url,
                title => title,
                description => description,
            }
        }
        ContentBlock::Paywall(PaywallBlock { text, .. }) => {
            context! {
                type => "paywall",
                text => text,
            }
        }
        ContentBlock::Poll(PollBlock {
            client_id,
            question,
            answers,
            settings,
            created_at,
            timestamp,
            ..
        }) => {
            let answer_values: Vec<Value> = answers
                .iter()
                .map(|a| {
                    context! {
                        client_id => &a.client_id,
                        answer_text => &a.answer_text,
                    }
                })
                .collect();
            let settings_value = settings.as_ref().map(|s| {
                context! {
                    multiple_choice => s.multiple_choice,
                    close_status => &s.close_status,
                    expire_after => s.expire_after,
                    source => &s.source,
                }
            });
            context! {
                type => "poll",
                client_id => client_id,
                question => question,
                answers => answer_values,
                settings => settings_value,
                created_at => created_at,
                timestamp => timestamp,
            }
        }
        _ => {
            context! {
                type => "unknown",
            }
        }
    }
}

/// Formats a Unix timestamp as a human-readable UTC date for note lines.
fn format_note_date(timestamp: i64) -> Option<String> {
    chrono::DateTime::from_timestamp(timestamp, 0)
        .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
}

/// Converts a Note to a minijinja Value
fn note_to_value(note: &Note) -> Value {
    context! {
        note_type => note.note_type.as_str(),
        timestamp => note.timestamp,
        date => format_note_date(note.timestamp),
        blog_name => &note.blog_name,
        blog_url => &note.blog_url,
        reply_text => &note.reply_text,
        added_text => &note.added_text,
        reblog_parent_blog_name => &note.reblog_parent_blog_name,
        tags => note.tags.clone(),
    }
}

/// Converts a post's captured notes to a minijinja Value
fn notes_to_value(notes: &PostNotes) -> Value {
    let note_values: Vec<Value> = notes.notes.iter().map(note_to_value).collect();
    let rollup_values: Vec<Value> = notes
        .rollup_notes
        .iter()
        .map(|group| {
            let group_notes: Vec<Value> = group.notes.iter().map(note_to_value).collect();
            context! {
                notes => group_notes,
                total_notes => group.total_notes,
                total_likes => group.total_likes,
                total_reblogs => group.total_reblogs,
            }
        })
        .collect();
    context! {
        total => notes.total_notes,
        notes => note_values,
        rollup_notes => rollup_values,
    }
}

/// Converts a TrailItem to a minijinja Value
fn trail_item_to_value(item: &TrailItem, no_embeds: bool) -> Value {
    let content: Vec<Value> = item
        .content
        .iter()
        .map(|b| content_block_to_value(b, no_embeds))
        .collect();

    let blog = item.blog.as_ref().map(|b| {
        context! {
            name => &b.name,
            url => &b.url,
            uuid => &b.uuid,
        }
    });

    let post = item.post.as_ref().map(|p| {
        context! {
            id => p.id.as_ref().map(PostId::as_str),
        }
    });

    context! {
        content => content,
        blog => blog,
        post => post,
        is_root_item => item.is_root_item.unwrap_or_default(),
    }
}

/// Template renderer for Tumblr posts
pub struct PostRenderer<'a> {
    env: Environment<'a>,
    template_name: &'static str,
    no_embeds: bool,
}

impl<'a> PostRenderer<'a> {
    /// Creates a new renderer with the default template
    pub fn new() -> anyhow::Result<Self> {
        Self::with_template(DEFAULT_TEMPLATE)
    }

    /// Creates a new renderer with a custom template string
    pub fn with_template(template_source: &'static str) -> anyhow::Result<Self> {
        let mut env = Environment::new();

        // Escape `{{ ... }}` expressions as HTML regardless of template name
        // (templates are registered as "post", which would otherwise disable it).
        env.set_auto_escape_callback(|_name| AutoEscape::Html);

        // render_block returns already-escaped HTML markup, so mark it safe to
        // avoid double-escaping it when interpolated with `{{ render_block(...) }}`.
        env.add_function("render_block", |block: Value| -> Value {
            Value::from_safe_string(render_block_from_value(&block))
        });

        // Neutralizes dangerous URL schemes for hrefs in templates and escapes
        // the attribute-significant characters. Returned as safe so minijinja
        // doesn't re-escape it (which would also mangle the URL's slashes).
        env.add_filter("safe_url", |url: Value| -> Value {
            Value::from_safe_string(html_escape(&sanitize_url(url.as_str().unwrap_or(""))))
        });

        env.add_template("post", template_source)?;

        Ok(Self {
            env,
            template_name: "post",
            no_embeds: false,
        })
    }

    /// With `--no-embeds`, provider embed HTML (the one raw-HTML passthrough
    /// in the trust model) is dropped from the template context; embeds
    /// render as plain links instead.
    pub fn set_no_embeds(&mut self, no_embeds: bool) {
        self.no_embeds = no_embeds;
    }

    /// Creates a new renderer loading a template from a file
    pub fn from_file(path: &camino::Utf8Path) -> anyhow::Result<Self> {
        let template_source = fs_err::read_to_string(path)?;
        // We need to leak the string to get a 'static lifetime
        // This is acceptable since templates are typically loaded once
        let leaked: &'static str = Box::leak(template_source.into_boxed_str());
        Self::with_template(leaked)
    }

    /// Renders a post to HTML
    ///
    /// `newer_href` is an optional relative link to the next-newer post for
    /// navigation; `notes` carries the post's captured notes when
    /// `--save-notes` is active.
    pub fn render(
        &self,
        post: &Post,
        newer_href: Option<&str>,
        notes: Option<&PostNotes>,
    ) -> anyhow::Result<String> {
        let template = self.env.get_template(self.template_name)?;
        let post_value = post_to_value(post, self.no_embeds);
        let ctx = context! {
            post => post_value,
            is_reblog => post.reblogged_from_name.is_some(),
            is_original => post.reblogged_from_name.is_none(),
            newer_href => newer_href,
            notes => notes.map(notes_to_value),
        };
        let result = template.render(ctx)?;
        Ok(result)
    }
}

impl PostRenderer<'_> {
    /// Creates a new renderer with the default template.
    ///
    /// # Panics
    /// Panics if the built-in default template fails to parse (should never happen).
    #[allow(clippy::expect_used)]
    pub fn default_renderer() -> Self {
        Self::new().expect("built-in default template failed to parse")
    }
}

/// Renders a block from a minijinja Value (used by the render_block template function)
fn render_block_from_value(block: &Value) -> String {
    let block_type = block
        .get_attr("type")
        .ok()
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();

    match block_type.as_str() {
        "text" => {
            let subtype = block
                .get_attr("subtype")
                .ok()
                .and_then(|v| v.as_str().map(|s| s.to_string()))
                .unwrap_or_default();
            // Prefer the pre-rendered formatting-aware HTML; fall back to escaping
            // the raw text (e.g. for custom-built blocks without text_html).
            let content = block
                .get_attr("text_html")
                .ok()
                .and_then(|v| v.as_str().map(|s| s.to_string()))
                .unwrap_or_else(|| {
                    let text = block
                        .get_attr("text")
                        .ok()
                        .and_then(|v| v.as_str().map(|s| s.to_string()))
                        .unwrap_or_default();
                    html_escape(&text)
                });
            format!(
                r#"<div class="content-block {subtype}">{content}</div>"#,
                subtype = html_escape(&subtype)
            )
        }
        "image" => {
            let mut html = String::new();
            if let Ok(media) = block.get_attr("media")
                && let Some(len) = media.len()
            {
                for i in 0..len {
                    if let Ok(m) = media.get_item(&Value::from(i)) {
                        let url = m
                            .get_attr("url")
                            .ok()
                            .and_then(|v| v.as_str().map(|s| s.to_string()))
                            .unwrap_or_default();
                        let alt = block
                            .get_attr("alt_text")
                            .ok()
                            .and_then(|v| v.as_str().map(|s| s.to_string()))
                            .unwrap_or_default();
                        let width = m
                            .get_attr("width")
                            .ok()
                            .and_then(|v| v.as_i64())
                            .map(|w| format!(r#" width="{w}""#))
                            .unwrap_or_default();
                        html.push_str(&format!(
                            r#"<figure class="content-block image"><img src="{url}" alt="{alt}"{width}>"#,
                            url = html_escape(&url),
                            alt = html_escape(&alt)
                        ));
                        if let Ok(caption) = block.get_attr("caption")
                            && let Some(cap) = caption.as_str()
                        {
                            html.push_str(&format!(
                                "<figcaption>{cap}</figcaption>",
                                cap = html_escape(cap)
                            ));
                        }
                        html.push_str("</figure>");
                    }
                }
            }
            html
        }
        "video" => {
            let mut html = String::from(r#"<div class="content-block video-embed">"#);
            // A native media file outranks provider embed markup: a local
            // (or at least direct) video file keeps playing after the
            // provider's embed endpoint dies, which is the point of an
            // archive.
            let media_len = block
                .get_attr("media")
                .ok()
                .and_then(|m| m.len())
                .unwrap_or(0);
            if media_len > 0
                && let Ok(media) = block.get_attr("media")
            {
                for i in 0..media_len {
                    if let Ok(m) = media.get_item(&Value::from(i)) {
                        let url = m
                            .get_attr("url")
                            .ok()
                            .and_then(|v| v.as_str().map(|s| s.to_string()))
                            .unwrap_or_default();
                        let width = m
                            .get_attr("width")
                            .ok()
                            .and_then(|v| v.as_i64())
                            .map(|w| format!(r#" width="{w}""#))
                            .unwrap_or_default();
                        html.push_str(&format!(
                            r#"<video controls src="{url}"{width}></video>"#,
                            url = html_escape(&url)
                        ));
                    }
                }
            } else if let Ok(embed) = block.get_attr("embed_html")
                && let Some(embed_str) = embed.as_str()
            {
                html.push_str(embed_str);
            } else if let Ok(url) = block.get_attr("url")
                && let Some(url_str) = url.as_str()
            {
                html.push_str(&format!(
                    r#"<a href="{url_str}">Video link</a>"#,
                    url_str = html_escape(&sanitize_url(url_str))
                ));
            }
            html.push_str("</div>");
            html
        }
        "audio" => {
            let mut html = String::from(r#"<div class="content-block audio-embed">"#);

            let title = block
                .get_attr("title")
                .ok()
                .and_then(|v| v.as_str().map(|s| s.to_string()));
            let artist = block
                .get_attr("artist")
                .ok()
                .and_then(|v| v.as_str().map(|s| s.to_string()));
            let album = block
                .get_attr("album")
                .ok()
                .and_then(|v| v.as_str().map(|s| s.to_string()));

            if title.is_some() || artist.is_some() || album.is_some() {
                html.push_str(r#"<div class="audio-info">"#);
                if let Some(t) = &title {
                    html.push_str(&format!(
                        r#"<span class="audio-title">{t}</span>"#,
                        t = html_escape(t)
                    ));
                }
                if let Some(a) = &artist {
                    html.push_str(&format!(
                        r#" <span class="audio-artist">by {a}</span>"#,
                        a = html_escape(a)
                    ));
                }
                if let Some(alb) = &album {
                    html.push_str(&format!(
                        r#" <span class="audio-album">({alb})</span>"#,
                        alb = html_escape(alb)
                    ));
                }
                html.push_str("</div>");
            }

            // As with video: a direct audio file outlives provider embed
            // markup, so it renders first.
            let media_len = block
                .get_attr("media")
                .ok()
                .and_then(|m| m.len())
                .unwrap_or(0);
            if media_len > 0
                && let Ok(media) = block.get_attr("media")
            {
                for i in 0..media_len {
                    if let Ok(m) = media.get_item(&Value::from(i)) {
                        let url = m
                            .get_attr("url")
                            .ok()
                            .and_then(|v| v.as_str().map(|s| s.to_string()))
                            .unwrap_or_default();
                        html.push_str(&format!(
                            r#"<audio controls src="{url}"></audio>"#,
                            url = html_escape(&url)
                        ));
                    }
                }
            } else if let Ok(embed) = block.get_attr("embed_html")
                && let Some(embed_str) = embed.as_str()
            {
                html.push_str(embed_str);
            } else if let Ok(url) = block.get_attr("url")
                && let Some(url_str) = url.as_str()
            {
                html.push_str(&format!(
                    r#"<a href="{url_str}">Audio link</a>"#,
                    url_str = html_escape(&sanitize_url(url_str))
                ));
            }
            html.push_str("</div>");
            html
        }
        "link" => {
            let url = block
                .get_attr("url")
                .ok()
                .and_then(|v| v.as_str().map(|s| s.to_string()))
                .unwrap_or_default();
            let title = block
                .get_attr("title")
                .ok()
                .and_then(|v| v.as_str().map(|s| s.to_string()))
                .unwrap_or_else(|| url.clone());
            let mut html = format!(
                r#"<div class="content-block link-block"><a href="{url}">{title}</a>"#,
                url = html_escape(&sanitize_url(&url)),
                title = html_escape(&title)
            );
            if let Ok(desc) = block.get_attr("description")
                && let Some(desc_str) = desc.as_str()
            {
                html.push_str(&format!(
                    "<p>{desc_str}</p>",
                    desc_str = html_escape(desc_str)
                ));
            }
            html.push_str("</div>");
            html
        }
        "paywall" => {
            let text = block
                .get_attr("text")
                .ok()
                .and_then(|v| v.as_str().map(|s| s.to_string()))
                .unwrap_or_else(|| "Premium content".to_string());
            format!(
                r#"<div class="content-block paywall">{text}</div>"#,
                text = html_escape(&text)
            )
        }
        "poll" => {
            let question = block
                .get_attr("question")
                .ok()
                .and_then(|v| v.as_str().map(|s| s.to_string()))
                .unwrap_or_default();
            let mut html = String::from(r#"<div class="content-block poll">"#);
            html.push_str(&format!(
                r#"<div class="poll-question">{question}</div>"#,
                question = html_escape(&question)
            ));
            html.push_str(r#"<ul class="poll-answers">"#);
            if let Ok(answers) = block.get_attr("answers")
                && let Some(len) = answers.len()
            {
                for i in 0..len {
                    if let Ok(a) = answers.get_item(&Value::from(i)) {
                        let text = a
                            .get_attr("answer_text")
                            .ok()
                            .and_then(|v| v.as_str().map(|s| s.to_string()))
                            .unwrap_or_default();
                        html.push_str(&format!("<li>{text}</li>", text = html_escape(&text)));
                    }
                }
            }
            html.push_str("</ul>");
            if let Ok(settings) = block.get_attr("settings") {
                let mut meta_parts: Vec<String> = Vec::new();
                if let Ok(mc) = settings.get_attr("multiple_choice")
                    && mc.is_true()
                {
                    meta_parts.push("Multiple choice".to_string());
                }
                if let Ok(status) = settings.get_attr("close_status")
                    && let Some(s) = status.as_str()
                {
                    meta_parts.push(html_escape(s));
                }
                if !meta_parts.is_empty() {
                    html.push_str(&format!(
                        r#"<div class="poll-meta">{}</div>"#,
                        meta_parts.join(" · ")
                    ));
                }
            }
            html.push_str("</div>");
            html
        }
        _ => String::new(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    fn minimal_post() -> Post {
        let json = serde_json::json!({
            "id_string": "123",
            "blog_name": "test",
            "post_url": "https://test.tumblr.com/post/123",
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
        });
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn html_escape_replaces_special_chars() {
        assert_eq!(
            html_escape(r#"<a href="x">&'"#),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#39;"
        );
    }

    #[test]
    fn render_escapes_text_block_content() {
        let mut post = minimal_post();
        post.content = vec![ContentBlock::text("<script>alert('xss')</script>")];

        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(html.contains("&lt;script&gt;"));
        assert!(!html.contains("<script>"));
    }

    #[test]
    fn render_sanitizes_post_url_href() {
        let mut post = minimal_post();
        post.post_url = "javascript:alert(1)".to_owned();
        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(!html.contains("javascript:"));
        assert!(html.contains(r##"<a href="#">"##));
    }

    #[test]
    fn render_keeps_normal_post_url_href() {
        let mut post = minimal_post();
        post.post_url = "https://test.tumblr.com/post/123".to_owned();
        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(html.contains(r#"<a href="https://test.tumblr.com/post/123">"#));
    }

    #[test]
    fn render_escapes_top_level_fields() {
        let mut post = minimal_post();
        post.blog_name = "<b>evil</b>".to_string();
        post.tags = vec!["<img src=x onerror=alert(1)>".to_string()];

        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(html.contains("&lt;b&gt;evil"));
        assert!(!html.contains("<img src=x"));
    }

    #[test]
    fn render_keeps_video_embed_html_raw() {
        let mut post = minimal_post();
        let block: ContentBlock = serde_json::from_value(serde_json::json!({
            "type": "video",
            "embed_html": "<iframe src=\"https://example.com\"></iframe>"
        }))
        .unwrap();
        post.content = vec![block];

        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        // Provider embed markup is trusted oEmbed HTML and must pass through unescaped.
        assert!(html.contains("<iframe src=\"https://example.com\"></iframe>"));
    }

    #[test]
    fn render_emits_audio_player_for_media() {
        let mut post = minimal_post();
        let block: ContentBlock = serde_json::from_value(serde_json::json!({
            "type": "audio",
            "media": { "url": "https://cdn.tumblr.com/track.mp3" }
        }))
        .unwrap();
        post.content = vec![block];

        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(html.contains(r#"<audio controls src="https://cdn.tumblr.com/track.mp3">"#));
    }

    fn text_block(text: &str, formatting: Vec<InlineFormat>) -> Post {
        let mut post = minimal_post();
        post.content = vec![TextBlock::new(text).formatting(formatting).into()];
        post
    }

    fn fmt(start: usize, end: usize, ty: &str) -> InlineFormat {
        InlineFormat::new(start..end, ty.into())
    }

    #[test]
    fn render_applies_bold_formatting() {
        let post = text_block("hello world", vec![fmt(0, 5, "bold")]);
        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(html.contains("<strong>hello</strong> world"));
    }

    #[test]
    fn render_applies_link_formatting() {
        let mut link = fmt(0, 4, "link");
        link.url = Some("https://example.com/?a=1&b=2".to_owned());
        let post = text_block("here", vec![link]);
        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(html.contains(r#"<a href="https://example.com/?a=1&amp;b=2">here</a>"#));
    }

    #[test]
    fn render_neutralizes_javascript_link() {
        let mut link = fmt(0, 4, "link");
        link.url = Some("javascript:alert(1)".to_owned());
        let post = text_block("here", vec![link]);
        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(!html.contains("javascript:"));
        assert!(html.contains(r##"<a href="#">here</a>"##));
    }

    #[test]
    fn render_neutralizes_obfuscated_javascript_link() {
        let mut link = fmt(0, 4, "link");
        // Embedded tab/newline that browsers ignore when resolving the scheme.
        link.url = Some("java\tscript:\nalert(1)".to_owned());
        let post = text_block("here", vec![link]);
        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(!html.to_ascii_lowercase().contains("javascript"));
    }

    #[test]
    fn render_drops_invalid_color() {
        let mut color = fmt(0, 3, "color");
        color.hex = Some("red;background:url(x)".to_owned());
        let post = text_block("abc", vec![color]);
        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(!html.contains("style="));
        assert!(html.contains("abc"));
    }

    #[test]
    fn render_keeps_valid_color() {
        let mut color = fmt(0, 3, "color");
        color.hex = Some("#ff0000".to_owned());
        let post = text_block("abc", vec![color]);
        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(html.contains(r#"<span style="color:#ff0000">abc</span>"#));
    }

    #[test]
    fn render_keeps_safe_link() {
        let mut link = fmt(0, 4, "link");
        link.url = Some("https://example.com/page".to_owned());
        let post = text_block("here", vec![link]);
        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(html.contains(r#"<a href="https://example.com/page">here</a>"#));
    }

    #[test]
    fn render_escapes_inside_formatting() {
        let post = text_block("a<b>c", vec![fmt(0, 5, "italic")]);
        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(html.contains("<em>a&lt;b&gt;c</em>"));
    }

    #[test]
    fn render_snaps_format_boundary_inside_surrogate_pair() {
        // 😀 is two UTF-16 code units; a boundary at index 1 lands between
        // them. It must snap to a code-point boundary instead of emitting
        // U+FFFD halves.
        let post = text_block("😀ab", vec![fmt(1, 4, "bold")]);
        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(!html.contains('\u{FFFD}'));
        assert!(html.contains("😀"));
        assert!(html.contains("ab</strong>"));
    }

    #[test]
    fn render_no_embeds_replaces_embed_with_link() {
        let mut post = minimal_post();
        let block: ContentBlock = serde_json::from_value(serde_json::json!({
            "type": "video",
            "provider": "youtube",
            "url": "https://www.youtube.com/watch?v=abc",
            "embed_html": "<iframe src=\"https://example.com\"></iframe>"
        }))
        .unwrap();
        post.content = vec![block];

        let mut renderer = PostRenderer::new().unwrap();
        renderer.set_no_embeds(true);
        let html = renderer.render(&post, None, None).unwrap();
        assert!(!html.contains("<iframe"));
        assert!(html.contains(r#"<a href="https://www.youtube.com/watch?v=abc">Video link</a>"#));
    }

    #[test]
    fn render_no_embeds_strips_audio_embed_html_too() {
        let mut post = minimal_post();
        let block: ContentBlock = serde_json::from_value(serde_json::json!({
            "type": "audio",
            "provider": "spotify",
            "url": "https://open.spotify.com/track/abc",
            "embed_html": "<iframe src=\"https://spotify.example\"></iframe>"
        }))
        .unwrap();
        post.content = vec![block];

        let mut renderer = PostRenderer::new().unwrap();
        renderer.set_no_embeds(true);
        let html = renderer.render(&post, None, None).unwrap();
        assert!(!html.contains("<iframe"));
        assert!(html.contains("Audio link"));
    }

    #[test]
    fn render_formatting_uses_utf16_offsets() {
        // The emoji is two UTF-16 code units, so bolding "bold" starts at index 2.
        let post = text_block("😀bold", vec![fmt(2, 6, "bold")]);
        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(html.contains("😀<strong>bold</strong>"));
    }

    #[test]
    fn render_overlapping_formatting_stays_well_formed() {
        // bold over [0,7), italic over [4,7) splits at index 4: the segment method
        // re-opens bold rather than spanning the boundary, which is redundant but
        // well-formed HTML.
        let post = text_block("abcdefg", vec![fmt(0, 7, "bold"), fmt(4, 7, "italic")]);
        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(html.contains("<strong>abcd</strong><strong><em>efg</em></strong>"));
    }

    #[test]
    fn render_text_block_applies_subtype_class() {
        let mut post = minimal_post();
        post.content = vec![ContentBlock::heading("A heading")];

        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(html.contains(r#"class="content-block heading1""#));
        assert!(html.contains("A heading"));
    }

    fn note(json: serde_json::Value) -> Note {
        serde_json::from_value(json).unwrap()
    }

    fn sample_notes() -> PostNotes {
        PostNotes {
            total_notes: 2,
            notes: vec![
                note(serde_json::json!({
                    "type": "like",
                    "timestamp": 1700000100,
                    "blog_name": "liker",
                    "blog_url": "https://liker.tumblr.com/",
                })),
                note(serde_json::json!({
                    "type": "reply",
                    "timestamp": 1700000200,
                    "blog_name": "replier",
                    "reply_text": "nice <script>alert(1)</script>",
                })),
            ],
            rollup_notes: vec![],
        }
    }

    #[test]
    fn render_without_notes_omits_details_block() {
        let post = minimal_post();
        let html = PostRenderer::new().unwrap().render(&post, None, None).unwrap();
        assert!(!html.contains("<details class=\"notes\">"));
    }

    #[test]
    fn render_notes_details_block() {
        let post = minimal_post();
        let notes = sample_notes();
        let html = PostRenderer::new()
            .unwrap()
            .render(&post, None, Some(&notes))
            .unwrap();
        assert!(html.contains("<details class=\"notes\">"));
        assert!(html.contains("2 notes"));
        // All notes archived → no truncation marker.
        assert!(!html.contains("archived)"));
        assert!(html.contains(r#"<a href="https://liker.tumblr.com/">liker</a>"#));
        assert!(html.contains("liked this"));
        assert!(html.contains("replied:"));
        // Reply text is untrusted and must be escaped.
        assert!(html.contains("&lt;script&gt;"));
        assert!(!html.contains("<script>alert"));
    }

    #[test]
    fn render_notes_marks_truncated_fetch() {
        let mut notes = sample_notes();
        notes.total_notes = 100;
        let post = minimal_post();
        let html = PostRenderer::new()
            .unwrap()
            .render(&post, None, Some(&notes))
            .unwrap();
        assert!(html.contains("100 notes"));
        assert!(html.contains("(2 archived)"));
    }

    #[test]
    fn render_notes_sanitizes_blog_url() {
        let mut notes = sample_notes();
        notes.notes[0].blog_url = Some("javascript:alert(1)".to_owned());
        let post = minimal_post();
        let html = PostRenderer::new()
            .unwrap()
            .render(&post, None, Some(&notes))
            .unwrap();
        assert!(!html.contains("javascript:"));
    }

    #[test]
    fn render_empty_notes_omits_details_block() {
        let post = minimal_post();
        let notes = PostNotes::default();
        let html = PostRenderer::new()
            .unwrap()
            .render(&post, None, Some(&notes))
            .unwrap();
        assert!(!html.contains("<details class=\"notes\">"));
    }

    #[test]
    fn a_queued_post_keeps_the_state_tumblr_returns() {
        let mut json = crate::test_support::post_json("1");
        json["state"] = serde_json::json!("queued");
        let post: Post = serde_json::from_value(json).unwrap();
        let renderer = PostRenderer::with_template("{{ post.state }}").unwrap();
        assert_eq!(renderer.render(&post, None, None).unwrap(), "queued");
    }

    #[test]
    fn booleans_tumblr_leaves_out_are_false_in_templates() {
        let mut json = crate::test_support::post_json("1");
        let object = json.as_object_mut().unwrap();
        object.remove("liked");
        object.remove("followed");
        object.insert("trail".to_owned(), serde_json::json!([{ "content": [] }]));
        let post: Post = serde_json::from_value(json).unwrap();
        let renderer = PostRenderer::with_template(
            "{{ post.liked }} {{ post.followed }} {{ post.trail[0].is_root_item }}",
        )
        .unwrap();
        assert_eq!(renderer.render(&post, None, None).unwrap(), "False False False");
    }

    #[test]
    fn test_post_renderer_default() {
        let renderer = PostRenderer::new().ok();
        assert!(renderer.is_some());
        assert_eq!(renderer.map(|r| r.template_name), Some("post"));
    }
}
