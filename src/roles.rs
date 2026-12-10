//! The 17 cursor roles of a Windows cursor scheme.

pub const ROLE_COUNT: usize = 17;

pub struct Role {
    /// Value name under `HKCU\Control Panel\Cursors`.
    pub reg_name: &'static str,
    /// Name shown in the Windows mouse settings.
    pub label: &'static str,
    /// Lower-case word sequences that identify the role in a file name.
    /// Longer matches win over shorter ones.
    pub phrases: &'static [&'static str],
}

/// In the order Windows stores them in a scheme.
pub const ROLES: [Role; ROLE_COUNT] = [
    Role {
        reg_name: "Arrow",
        label: "Normal Select",
        phrases: &["normal select", "normal", "arrow", "pointer", "default"],
    },
    Role {
        reg_name: "Help",
        label: "Help Select",
        phrases: &["help select", "help", "question"],
    },
    Role {
        reg_name: "AppStarting",
        label: "Working in Background",
        phrases: &[
            "working in background",
            "working",
            "background",
            "appstarting",
            "app starting",
            "progress",
        ],
    },
    Role {
        reg_name: "Wait",
        label: "Busy",
        phrases: &["busy", "wait", "loading"],
    },
    Role {
        reg_name: "Crosshair",
        label: "Precision Select",
        phrases: &["precision select", "precision", "crosshair", "cross"],
    },
    Role {
        reg_name: "IBeam",
        label: "Text Select",
        phrases: &["text select", "text", "ibeam", "i beam", "beam"],
    },
    Role {
        reg_name: "NWPen",
        label: "Handwriting",
        phrases: &["handwriting", "hand writing", "nwpen", "pen"],
    },
    Role {
        reg_name: "No",
        label: "Unavailable",
        phrases: &["unavailable", "not allowed", "no", "forbidden", "unavail"],
    },
    Role {
        reg_name: "SizeNS",
        label: "Vertical Resize",
        phrases: &["vertical resize", "vertical", "sizens", "size ns", "ns resize", "vert"],
    },
    Role {
        reg_name: "SizeWE",
        label: "Horizontal Resize",
        phrases: &[
            "horizontal resize",
            "horizontal",
            "sizewe",
            "size we",
            "ew resize",
            "horz",
            "horiz",
        ],
    },
    Role {
        reg_name: "SizeNWSE",
        label: "Diagonal Resize 1",
        phrases: &[
            "diagonal resize 1",
            "diagonal 1",
            "diag 1",
            "dgn 1",
            "sizenwse",
            "size nwse",
            "nwse",
        ],
    },
    Role {
        reg_name: "SizeNESW",
        label: "Diagonal Resize 2",
        phrases: &[
            "diagonal resize 2",
            "diagonal 2",
            "diag 2",
            "dgn 2",
            "sizenesw",
            "size nesw",
            "nesw",
        ],
    },
    Role {
        reg_name: "SizeAll",
        label: "Move",
        phrases: &["move", "sizeall", "size all"],
    },
    Role {
        reg_name: "UpArrow",
        label: "Alternate Select",
        phrases: &["alternate select", "alternate", "uparrow", "up arrow"],
    },
    Role {
        reg_name: "Hand",
        label: "Link Select",
        phrases: &["link select", "link", "hand"],
    },
    Role {
        reg_name: "Pin",
        label: "Location Select",
        phrases: &["location select", "location", "pin"],
    },
    Role {
        reg_name: "Person",
        label: "Person Select",
        phrases: &["person select", "person"],
    },
];

/// Index of the role with the given registry value name (case-insensitive).
pub fn by_reg_name(name: &str) -> Option<usize> {
    ROLES.iter().position(|r| r.reg_name.eq_ignore_ascii_case(name.trim()))
}
