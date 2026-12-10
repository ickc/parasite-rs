//! The XHTML check: every HTML page para.site writes parses as XML.

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;

/// Whether `html` is well-formed XML: one root element, tags that match,
/// attributes once each, quoted and without `<`, only XML's five named
/// entities. The
/// error names the first fault and its line.
pub fn xhtml(html: &str) -> Result<(), String> {
    let mut reader = Reader::from_str(html);
    let (mut depth, mut roots) = (0usize, 0usize);
    loop {
        let at = reader.buffer_position() as usize;
        let fault = |e: &dyn std::fmt::Display| {
            let line = 1 + html.as_bytes()[..at.min(html.len())]
                .iter()
                .filter(|&&b| b == b'\n')
                .count();
            format!("line {line}: {e}")
        };
        let event = reader.read_event().map_err(|e| fault(&e))?;
        match &event {
            Event::Start(e) | Event::Empty(e) => {
                if depth == 0 {
                    roots += 1;
                    if roots > 1 {
                        return Err(fault(&"a second root element"));
                    }
                }
                for a in e.attributes().with_checks(true) {
                    let a = a.map_err(|e| fault(&e))?;
                    // XML's AttValue holds no `<`; quick-xml finds a tag's
                    // end by its `>` and does not look
                    if a.value.contains('<') {
                        let name: &str = a.key.as_ref();
                        return Err(fault(&format!("`<` in the value of `{name}`")));
                    }
                    a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_err(|e| fault(&e))?;
                }
                if matches!(event, Event::Start(_)) {
                    depth += 1;
                }
            }
            Event::End(_) => depth -= 1,
            Event::GeneralRef(r) => {
                let known = match r.is_char_ref() {
                    true => r.resolve_char_ref().map_err(|e| fault(&e))?.is_some(),
                    false => resolve_predefined_entity(r).is_some(),
                };
                if !known {
                    return Err(fault(&format!("&{};: not an XML entity", &**r)));
                }
            }
            Event::Text(t) if depth == 0 && !t.trim_ascii().is_empty() => {
                return Err(fault(&"text outside the root element"));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    match (roots, depth) {
        (0, _) => Err("no root element".into()),
        (_, 0) => Ok(()),
        _ => Err("the document ends inside an element".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::xhtml;

    #[test]
    fn faults() {
        assert!(xhtml("<!DOCTYPE html>\n<html><br /><p a=\"&amp;&#x21A9;\">x</p></html>\n").is_ok());
        for bad in [
            "<html><br></html>",
            "<html><p>x</html>",
            "<html>&nbsp;</html>",
            "<html><p a=\"1\" a=\"2\"/></html>",
            "<html><p a=1/></html>",
            "<html><a title=\"a < b\"/></html>",
            "<html><a title=\"a & b\"/></html>",
            "<html>a & b</html>",
            "<html/><html/>",
            "x<html/>",
            "<html>",
            "",
        ] {
            assert!(xhtml(bad).is_err(), "{bad}");
        }
        assert_eq!(
            xhtml("<html>\n<p>&nbsp;</p></html>").unwrap_err(),
            "line 2: &nbsp;: not an XML entity"
        );
        assert_eq!(
            xhtml("<html>\n<a title=\"a < b\"/></html>").unwrap_err(),
            "line 2: `<` in the value of `title`"
        );
    }
}
