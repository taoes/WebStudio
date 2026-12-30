//! DLNA/UPnP 的 XML 报文：设备描述、服务描述（SCPD）、SOAP 应答与 DIDL-Lite。
//!
//! 请求体只做最小化解析：客户端发来的 SOAP 参数只取我们需要的几个字段，
//! 其余内容忽略，避免引入完整 XML 解析器。所有输出的动态文本都经过转义。

use regex::Regex;

use super::content::{Child, ChildKind, upnp_class};

/// ContentDirectory 服务类型。
pub const CONTENT_DIRECTORY: &str = "urn:schemas-upnp-org:service:ContentDirectory:1";
/// ConnectionManager 服务类型。
pub const CONNECTION_MANAGER: &str = "urn:schemas-upnp-org:service:ConnectionManager:1";
/// MediaServer 设备类型。
pub const MEDIA_SERVER: &str = "urn:schemas-upnp-org:device:MediaServer:1";

/// 转义 XML 文本与属性值中的特殊字符。
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

/// 反转义 SOAP 参数中的实体引用。`&amp;` 必须最后处理，否则 `&amp;lt;` 会被错误地还原为 `<`。
pub fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// 从 SOAP 请求体中取出指定参数的文本，忽略命名空间前缀与属性。找不到时返回 None。
pub fn soap_arg(body: &str, name: &str) -> Option<String> {
    // name 只来自本模块的常量，不含正则特殊字符；这里不做额外转义。
    let pattern =
        format!(r"(?s)<(?:[A-Za-z0-9_]+:)?{name}(?:\s[^>]*)?>(.*?)</(?:[A-Za-z0-9_]+:)?{name}>");
    let re = Regex::new(&pattern).ok()?;
    re.captures(body).map(|caps| unescape(caps[1].trim()))
}

/// 设备描述 `device.xml`。`base_url` 形如 `http://192.168.1.2:8200`，服务的相对地址都基于它。
pub fn device_description(base_url: &str, friendly_name: &str, uuid: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<root xmlns="urn:schemas-upnp-org:device-1-0" xmlns:dlna="urn:schemas-dlna-org:device-1-0">
  <specVersion><major>1</major><minor>0</minor></specVersion>
  <URLBase>{base}</URLBase>
  <device>
    <deviceType>{MEDIA_SERVER}</deviceType>
    <friendlyName>{name}</friendlyName>
    <manufacturer>WebStudio</manufacturer>
    <modelName>WebStudio DLNA</modelName>
    <modelNumber>1</modelNumber>
    <UDN>uuid:{uuid}</UDN>
    <dlna:X_DLNADOC>DMS-1.50</dlna:X_DLNADOC>
    <serviceList>
      <service>
        <serviceType>{CONTENT_DIRECTORY}</serviceType>
        <serviceId>urn:upnp-org:serviceId:ContentDirectory</serviceId>
        <SCPDURL>/ContentDirectory.xml</SCPDURL>
        <controlURL>/control/ContentDirectory</controlURL>
        <eventSubURL>/event/ContentDirectory</eventSubURL>
      </service>
      <service>
        <serviceType>{CONNECTION_MANAGER}</serviceType>
        <serviceId>urn:upnp-org:serviceId:ConnectionManager</serviceId>
        <SCPDURL>/ConnectionManager.xml</SCPDURL>
        <controlURL>/control/ConnectionManager</controlURL>
        <eventSubURL>/event/ConnectionManager</eventSubURL>
      </service>
    </serviceList>
  </device>
</root>
"#,
        base = escape(base_url),
        name = escape(friendly_name),
        uuid = escape(uuid),
    )
}

/// ContentDirectory 的服务描述（SCPD）。只声明本服务实现的动作与状态变量。
pub const CONTENT_DIRECTORY_SCPD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<scpd xmlns="urn:schemas-upnp-org:service-1-0">
  <specVersion><major>1</major><minor>0</minor></specVersion>
  <actionList>
    <action>
      <name>Browse</name>
      <argumentList>
        <argument><name>ObjectID</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_ObjectID</relatedStateVariable></argument>
        <argument><name>BrowseFlag</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_BrowseFlag</relatedStateVariable></argument>
        <argument><name>Filter</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_Filter</relatedStateVariable></argument>
        <argument><name>StartingIndex</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_Index</relatedStateVariable></argument>
        <argument><name>RequestedCount</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_Count</relatedStateVariable></argument>
        <argument><name>SortCriteria</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_SortCriteria</relatedStateVariable></argument>
        <argument><name>Result</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_Result</relatedStateVariable></argument>
        <argument><name>NumberReturned</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_Count</relatedStateVariable></argument>
        <argument><name>TotalMatches</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_Count</relatedStateVariable></argument>
        <argument><name>UpdateID</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_UpdateID</relatedStateVariable></argument>
      </argumentList>
    </action>
    <action>
      <name>GetSearchCapabilities</name>
      <argumentList>
        <argument><name>SearchCaps</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_SearchCapabilities</relatedStateVariable></argument>
      </argumentList>
    </action>
    <action>
      <name>GetSortCapabilities</name>
      <argumentList>
        <argument><name>SortCaps</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_SortCapabilities</relatedStateVariable></argument>
      </argumentList>
    </action>
    <action>
      <name>GetSystemUpdateID</name>
      <argumentList>
        <argument><name>Id</name><direction>out</direction><relatedStateVariable>SystemUpdateID</relatedStateVariable></argument>
      </argumentList>
    </action>
  </actionList>
  <serviceStateTable>
    <stateVariable sendEvents="yes"><name>SystemUpdateID</name><dataType>ui4</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_ObjectID</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_Result</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_SearchCapabilities</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_SortCapabilities</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_SortCriteria</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_BrowseFlag</name><dataType>string</dataType>
      <allowedValueList><allowedValue>BrowseMetadata</allowedValue><allowedValue>BrowseDirectChildren</allowedValue></allowedValueList>
    </stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_Filter</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_Index</name><dataType>ui4</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_Count</name><dataType>ui4</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_UpdateID</name><dataType>ui4</dataType></stateVariable>
  </serviceStateTable>
</scpd>
"#;

/// ConnectionManager 的服务描述（SCPD）。只实现 GetProtocolInfo，客户端靠它判断支持的格式。
pub const CONNECTION_MANAGER_SCPD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<scpd xmlns="urn:schemas-upnp-org:service-1-0">
  <specVersion><major>1</major><minor>0</minor></specVersion>
  <actionList>
    <action>
      <name>GetProtocolInfo</name>
      <argumentList>
        <argument><name>Source</name><direction>out</direction><relatedStateVariable>SourceProtocolInfo</relatedStateVariable></argument>
        <argument><name>Sink</name><direction>out</direction><relatedStateVariable>SinkProtocolInfo</relatedStateVariable></argument>
      </argumentList>
    </action>
  </actionList>
  <serviceStateTable>
    <stateVariable sendEvents="yes"><name>SourceProtocolInfo</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="yes"><name>SinkProtocolInfo</name><dataType>string</dataType></stateVariable>
  </serviceStateTable>
</scpd>
"#;

/// 包装 SOAP 应答信封。`inner` 为 `<u:XxxResponse>` 元素。
pub fn soap_envelope(inner: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/">
  <s:Body>{inner}</s:Body>
</s:Envelope>
"#
    )
}

/// SOAP 错误应答。UPnP 错误码见 ContentDirectory 规范：401 无效动作，701 对象不存在，402 参数无效。
pub fn soap_fault(code: u16, description: &str) -> String {
    soap_envelope(&format!(
        r#"<s:Fault><faultcode>s:Client</faultcode><faultstring>UPnPError</faultstring><detail><UPnPError xmlns="urn:schemas-upnp-org:control-1-0"><errorCode>{code}</errorCode><errorDescription>{}</errorDescription></UPnPError></detail></s:Fault>"#,
        escape(description)
    ))
}

/// Browse 应答。`didl` 为 DIDL-Lite 文档，会被转义后放入 `Result`。
pub fn browse_response(didl: &str, returned: usize, total: usize) -> String {
    soap_envelope(&format!(
        r#"<u:BrowseResponse xmlns:u="{CONTENT_DIRECTORY}"><Result>{}</Result><NumberReturned>{returned}</NumberReturned><TotalMatches>{total}</TotalMatches><UpdateID>0</UpdateID></u:BrowseResponse>"#,
        escape(didl)
    ))
}

/// 把对象列表转为 DIDL-Lite 文档。媒体 URL 为 `{base_url}/media/{id}`。
pub fn didl(children: &[Child], base_url: &str) -> String {
    let mut out = String::from(
        r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/">"#,
    );
    for child in children {
        let id = escape(&child.id);
        let parent = escape(&child.parent_id);
        let title = escape(&child.title);
        match &child.kind {
            ChildKind::Container => {
                out.push_str(&format!(
                    r#"<container id="{id}" parentID="{parent}" restricted="1"><dc:title>{title}</dc:title><upnp:class>object.container.storageFolder</upnp:class></container>"#
                ));
            }
            ChildKind::Item { media, size } => {
                let url = escape(&format!("{base_url}/media/{}", child.id));
                out.push_str(&format!(
                    r#"<item id="{id}" parentID="{parent}" restricted="1"><dc:title>{title}</dc:title><upnp:class>{class}</upnp:class><res protocolInfo="http-get:*:{mime}:*" size="{size}">{url}</res></item>"#,
                    class = upnp_class(media.kind),
                    mime = media.mime,
                ));
            }
        }
    }
    out.push_str("</DIDL-Lite>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fileservice::dlna::content::{MediaKind, MediaType, object_id};

    #[test]
    fn 转义与反转义互逆() {
        let raw = r#"a&b <c> "d" 'e' &amp;"#;
        assert_eq!(unescape(&escape(raw)), raw);
        assert_eq!(escape("<x>"), "&lt;x&gt;");
    }

    #[test]
    fn 反转义不会二次展开实体() {
        assert_eq!(unescape("&amp;lt;"), "&lt;");
    }

    #[test]
    fn 读取_soap_参数忽略前缀与实体() {
        let body = r#"<u:Browse xmlns:u="x"><ObjectID>p1&amp;2</ObjectID><BrowseFlag>BrowseDirectChildren</BrowseFlag><StartingIndex>5</StartingIndex></u:Browse>"#;
        assert_eq!(soap_arg(body, "ObjectID").as_deref(), Some("p1&2"));
        assert_eq!(soap_arg(body, "StartingIndex").as_deref(), Some("5"));
        let prefixed = r#"<s:Body><m:RequestedCount xmlns:m="x">20</m:RequestedCount></s:Body>"#;
        assert_eq!(soap_arg(prefixed, "RequestedCount").as_deref(), Some("20"));
        assert_eq!(soap_arg(body, "Missing"), None);
    }

    #[test]
    fn 设备描述包含服务地址与转义后的名称() {
        let xml = device_description("http://10.0.0.2:8200", "客厅 & 书房", "1234");
        assert!(xml.contains("<friendlyName>客厅 &amp; 书房</friendlyName>"));
        assert!(xml.contains("<UDN>uuid:1234</UDN>"));
        assert!(xml.contains("<controlURL>/control/ContentDirectory</controlURL>"));
        assert!(xml.contains("<URLBase>http://10.0.0.2:8200</URLBase>"));
    }

    #[test]
    fn didl_中的媒体_url_与标题被正确转义() {
        let child = Child {
            id: object_id("m1", "a&b.mp4"),
            parent_id: object_id("m1", ""),
            title: "a&b <1>.mp4".to_string(),
            kind: ChildKind::Item {
                media: MediaType {
                    mime: "video/mp4",
                    kind: MediaKind::Video,
                },
                size: 9,
            },
        };
        let xml = didl(std::slice::from_ref(&child), "http://h:8200");
        assert!(xml.contains("<dc:title>a&amp;b &lt;1&gt;.mp4</dc:title>"));
        assert!(xml.contains("object.item.videoItem"));
        assert!(xml.contains(&format!("http://h:8200/media/{}", escape(&child.id))));
        assert!(xml.contains(r#"protocolInfo="http-get:*:video/mp4:*""#));
    }

    #[test]
    fn 应答信封中的_didl_被转义为文本() {
        let response = browse_response("<DIDL-Lite/>", 0, 0);
        assert!(response.contains("&lt;DIDL-Lite/&gt;"));
        assert!(response.contains("<TotalMatches>0</TotalMatches>"));
    }

    #[test]
    fn 错误应答包含错误码() {
        let fault = soap_fault(701, "No such object");
        assert!(fault.contains("<errorCode>701</errorCode>"));
    }
}
