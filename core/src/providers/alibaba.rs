pub(crate) struct Region {
    pub id: &'static str,
    pub label: &'static str,
    pub dashscope_host: Option<&'static str>,
}

// Model Studio regional endpoints: https://help.aliyun.com/zh/model-studio/regions/
pub(crate) const DEFAULT_REGION: &str = "ap-southeast-1";
pub(crate) const REGIONS: &[Region] = &[
    Region {
        id: DEFAULT_REGION,
        label: "Singapore",
        dashscope_host: Some("dashscope-intl.aliyuncs.com"),
    },
    Region {
        id: "cn-beijing",
        label: "China (Beijing)",
        dashscope_host: Some("dashscope.aliyuncs.com"),
    },
    Region {
        id: "cn-hongkong",
        label: "China (Hong Kong)",
        dashscope_host: Some("cn-hongkong.dashscope.aliyuncs.com"),
    },
    Region {
        id: "eu-central-1",
        label: "Germany (Frankfurt)",
        dashscope_host: None,
    },
    Region {
        id: "ap-northeast-1",
        label: "Japan (Tokyo)",
        dashscope_host: None,
    },
    Region {
        id: "us-east-1",
        label: "US (Virginia)",
        dashscope_host: Some("dashscope-us.aliyuncs.com"),
    },
];

pub(crate) fn canonical_id(id: &str) -> &str {
    match id {
        "singapore" => DEFAULT_REGION,
        "china_beijing" => "cn-beijing",
        id => id,
    }
}

pub(crate) fn region(id: Option<&str>) -> Result<&'static Region, String> {
    let id = canonical_id(id.unwrap_or_default());
    REGIONS
        .iter()
        .find(|region| region.id == id)
        .ok_or_else(|| format!("Unsupported Alibaba Cloud region: {id}"))
}

impl Region {
    pub fn workspace_host(&self, workspace: Option<&str>) -> Result<String, &'static str> {
        let workspace = workspace.unwrap_or_default().trim();
        if workspace.is_empty() {
            return Err("Alibaba Cloud Workspace ID is not configured");
        }
        if workspace.len() > 128
            || !workspace
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("The Alibaba Cloud Workspace ID is invalid");
        }
        Ok(format!("{workspace}.{}.maas.aliyuncs.com", self.id))
    }

    pub fn http_host(&self, workspace: Option<&str>) -> Result<String, &'static str> {
        if workspace.is_none_or(|value| value.trim().is_empty()) {
            return self
                .dashscope_host
                .map(str::to_owned)
                .ok_or("The selected Alibaba Cloud region requires a Workspace ID");
        }
        self.workspace_host(workspace)
    }
}
