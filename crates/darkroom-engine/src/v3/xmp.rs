use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

use super::document::DevelopDocumentV3;

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn extract_tag_or_attr<'a>(xml: &'a str, name: &str) -> Option<String> {
    let attr_needle = format!("{name}=\"");
    if let Some(start) = xml.find(&attr_needle) {
        let rest = &xml[start + attr_needle.len()..];
        if let Some(end) = rest.find('"') {
            return Some(rest[..end].to_owned());
        }
    }
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    if let Some(start) = xml.find(&open) {
        let rest = &xml[start + open.len()..];
        if let Some(end) = rest.find(&close) {
            return Some(rest[..end].trim().to_owned());
        }
    }
    None
}

pub fn parse_develop_xmp(xml: &str) -> Option<DevelopDocumentV3> {
    if let Some(b64) = extract_tag_or_attr(xml, "darkroom:DevelopDocumentV3")
        && let Ok(bytes) = BASE64.decode(b64.trim())
        && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes)
        && let Ok(doc) = DevelopDocumentV3::from_json(&val)
    {
        return Some(doc);
    }
    // Fallback: parse basic crs:* attributes for interoperability with Lightroom XMP sidecars.
    let mut doc = DevelopDocumentV3::default();
    let mut found = false;
    if let Some(v) = extract_tag_or_attr(xml, "crs:Exposure2012").and_then(|s| s.parse::<f64>().ok()) {
        doc.tone.basic.exposure = v.clamp(-5.0, 5.0);
        found = true;
    }
    if let Some(v) = extract_tag_or_attr(xml, "crs:Contrast2012").and_then(|s| s.parse::<f64>().ok()) {
        doc.tone.basic.contrast = v.clamp(-100.0, 100.0);
        found = true;
    }
    if let Some(v) = extract_tag_or_attr(xml, "crs:Highlights2012").and_then(|s| s.parse::<f64>().ok()) {
        doc.tone.basic.highlights = v.clamp(-100.0, 100.0);
        found = true;
    }
    if let Some(v) = extract_tag_or_attr(xml, "crs:Shadows2012").and_then(|s| s.parse::<f64>().ok()) {
        doc.tone.basic.shadows = v.clamp(-100.0, 100.0);
        found = true;
    }
    if let Some(v) = extract_tag_or_attr(xml, "crs:Whites2012").and_then(|s| s.parse::<f64>().ok()) {
        doc.tone.basic.whites = v.clamp(-100.0, 100.0);
        found = true;
    }
    if let Some(v) = extract_tag_or_attr(xml, "crs:Blacks2012").and_then(|s| s.parse::<f64>().ok()) {
        doc.tone.basic.blacks = v.clamp(-100.0, 100.0);
        found = true;
    }
    if let Some(v) = extract_tag_or_attr(xml, "crs:Vibrance").and_then(|s| s.parse::<f64>().ok()) {
        doc.color.global.vibrance = v.clamp(-100.0, 100.0);
        found = true;
    }
    if let Some(v) = extract_tag_or_attr(xml, "crs:Saturation").and_then(|s| s.parse::<f64>().ok()) {
        doc.color.global.saturation = v.clamp(-100.0, 100.0);
        found = true;
    }
    found.then_some(doc)
}

pub fn serialize_develop_xmp(
    doc: &DevelopDocumentV3,
    rating: Option<u8>,
    label: Option<&str>,
    title: Option<&str>,
    caption: Option<&str>,
    copyright: Option<&str>,
    keywords: &[String],
) -> String {
    let mut clean = doc.clone();
    clean.compatibility.legacy_v2 = None;
    let payload_b64 = BASE64.encode(serde_json::to_vec(&clean).unwrap_or_default());

    let b = &doc.tone.basic;
    let mut attrs = Vec::new();
    attrs.push(format!("crs:Exposure2012=\"{:.2}\"", b.exposure));
    attrs.push(format!("crs:Contrast2012=\"{:.0}\"", b.contrast));
    attrs.push(format!("crs:Highlights2012=\"{:.0}\"", b.highlights));
    attrs.push(format!("crs:Shadows2012=\"{:.0}\"", b.shadows));
    attrs.push(format!("crs:Whites2012=\"{:.0}\"", b.whites));
    attrs.push(format!("crs:Blacks2012=\"{:.0}\"", b.blacks));
    attrs.push(format!("crs:Vibrance=\"{:.0}\"", doc.color.global.vibrance));
    attrs.push(format!("crs:Saturation=\"{:.0}\"", doc.color.global.saturation));
    attrs.push(format!("crs:Texture=\"{:.0}\"", doc.presence.texture));
    attrs.push(format!("crs:Clarity2012=\"{:.0}\"", doc.presence.clarity));
    attrs.push(format!("crs:Dehaze=\"{:.0}\"", doc.presence.dehaze));
    attrs.push(format!("crs:Sharpness=\"{:.0}\"", doc.detail.sharpening.sharpening));
    attrs.push(format!(
        "crs:LuminanceSmoothing=\"{:.0}\"",
        doc.detail.noise_reduction.noise_reduction
    ));
    attrs.push(format!(
        "crs:ColorNoiseReduction=\"{:.0}\"",
        doc.detail.noise_reduction.color_noise_reduction
    ));
    attrs.push(format!(
        "crs:PostCropVignetteAmount=\"{:.0}\"",
        doc.effects.post_crop.vignette
    ));
    attrs.push(format!("crs:GrainAmount=\"{:.0}\"", doc.effects.post_crop.grain));
    if let Some(r) = rating {
        attrs.push(format!("xmp:Rating=\"{r}\""));
    }
    if let Some(l) = label {
        attrs.push(format!("xmp:Label=\"{}\"", xml_escape(l)));
    }

    let mut children = String::new();
    children.push_str(&format!(
        "   <darkroom:DevelopDocumentV3>{payload_b64}</darkroom:DevelopDocumentV3>\n"
    ));
    if let Some(t) = title.filter(|s| !s.is_empty()) {
        children.push_str(&format!(
            "   <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>\n",
            xml_escape(t)
        ));
    }
    if let Some(c) = caption.filter(|s| !s.is_empty()) {
        children.push_str(&format!(
            "   <dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:description>\n",
            xml_escape(c)
        ));
    }
    if let Some(r) = copyright.filter(|s| !s.is_empty()) {
        children.push_str(&format!(
            "   <dc:rights><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:rights>\n",
            xml_escape(r)
        ));
    }
    if !keywords.is_empty() {
        children.push_str("   <dc:subject><rdf:Bag>");
        for kw in keywords {
            children.push_str(&format!("<rdf:li>{}</rdf:li>", xml_escape(kw)));
        }
        children.push_str("</rdf:Bag></dc:subject>\n");
    }

    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
 <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
  <rdf:Description rdf:about=\"\"\n\
    xmlns:crs=\"http://ns.adobe.com/camera-raw-settings/1.0/\"\n\
    xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n\
    xmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n\
    xmlns:darkroom=\"http://darkroom.app/ns/1.0/\"\n\
    {}>\n\
{}\
  </rdf:Description>\n\
 </rdf:RDF>\n\
</x:xmpmeta>\n\
<?xpacket end=\"w\"?>",
        attrs.join("\n    "),
        children
    )
}
