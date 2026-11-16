import type { SVGProps } from "react";

type IconProps = Omit<SVGProps<SVGSVGElement>, "children"> & { size?: number };

function iconProps({ size = 18, ...props }: IconProps) {
  return {
    width: size,
    height: size,
    viewBox: "0 0 24 24",
    fill: "none",
    stroke: "currentColor",
    strokeWidth: 1.6,
    strokeLinecap: "round" as const,
    strokeLinejoin: "round" as const,
    "aria-hidden": true,
    focusable: false,
    ...props,
  };
}

export function FolderIcon(props: IconProps) {
  return (
    <svg {...iconProps(props)}>
      <path d="M4.75 7.25a2 2 0 0 1 2-2h3.1l1.65 1.8h5.75a2 2 0 0 1 2 2v7.7a2 2 0 0 1-2 2H6.75a2 2 0 0 1-2-2z" />
    </svg>
  );
}

export function BookIcon(props: IconProps) {
  return (
    <svg {...iconProps(props)}>
      <path d="M5 5.5h4.5c1.4 0 2.5.7 2.5 2v11c0-1.3-1.1-2-2.5-2H5zM19 5.5h-4.5c-1.4 0-2.5.7-2.5 2v11c0-1.3 1.1-2 2.5-2H19z" />
    </svg>
  );
}

export function AgentIcon(props: IconProps) {
  return (
    <svg {...iconProps(props)}>
      <path d="M4.75 5.75h14.5v9.5h-8.1L6.4 18.4v-3.15H4.75z" />
      <path d="M8.5 9.5h.01M12 9.5h.01M15.5 9.5h.01" strokeWidth={2.2} />
    </svg>
  );
}

export function SettingsIcon(props: IconProps) {
  return (
    <svg {...iconProps(props)}>
      <path d="M4.5 7.5h15M4.5 12h15M4.5 16.5h15" />
      <circle cx="8.5" cy="7.5" r="1.6" fill="var(--surface-panel)" />
      <circle cx="15" cy="12" r="1.6" fill="var(--surface-panel)" />
      <circle cx="10" cy="16.5" r="1.6" fill="var(--surface-panel)" />
    </svg>
  );
}

export function SearchIcon(props: IconProps) {
  return (
    <svg {...iconProps(props)}>
      <circle cx="10.5" cy="10.5" r="5.5" />
      <path d="m15 15 4 4" />
    </svg>
  );
}

export function GitBranchIcon(props: IconProps) {
  return (
    <svg {...iconProps(props)}>
      <circle cx="7.5" cy="6" r="1.75" />
      <circle cx="16.5" cy="6" r="1.75" />
      <circle cx="7.5" cy="18" r="1.75" />
      <path d="M7.5 7.75v8.5M16.5 7.75v1.5c0 2-1.5 3-4 3h-5" />
    </svg>
  );
}

export function ChevronIcon({
  size = 14,
  open = false,
  ...props
}: IconProps & { open?: boolean }) {
  return (
    <svg
      {...iconProps({ size, ...props })}
      className={["chevron", open ? "is-open" : "", props.className ?? ""]
        .filter(Boolean)
        .join(" ")}
    >
      <path d="m9 6 6 6-6 6" />
    </svg>
  );
}

export function RefreshIcon(props: IconProps) {
  return (
    <svg {...iconProps(props)}>
      <path d="M19 8.5V5h-3.5M5 15.5V19h3.5" />
      <path d="M18.1 5.9a7.5 7.5 0 0 0-12.6 2.3M5.9 18.1a7.5 7.5 0 0 0 12.6-2.3" />
    </svg>
  );
}

export function CloseIcon(props: IconProps) {
  return (
    <svg {...iconProps(props)}>
      <path d="m6.5 6.5 11 11M17.5 6.5l-11 11" />
    </svg>
  );
}

export function SendIcon(props: IconProps) {
  return (
    <svg {...iconProps(props)}>
      <path d="M12 19V5M6.5 10.5 12 5l5.5 5.5" />
    </svg>
  );
}

export function StopIcon(props: IconProps) {
  return (
    <svg {...iconProps(props)}>
      <rect x="7" y="7" width="10" height="10" rx="1.5" />
    </svg>
  );
}

export function AlertIcon(props: IconProps) {
  return (
    <svg {...iconProps(props)}>
      <circle cx="12" cy="12" r="8.25" />
      <path d="M12 7.8v5.1M12 16.1h.01" strokeWidth={2.1} />
    </svg>
  );
}

export function CheckIcon(props: IconProps) {
  return (
    <svg {...iconProps(props)}>
      <path d="m5.5 12.5 4 4 9-9" />
    </svg>
  );
}

export function PlusIcon(props: IconProps) {
  return (
    <svg {...iconProps(props)}>
      <path d="M12 5.5v13M5.5 12h13" />
    </svg>
  );
}

export function LinkIcon(props: IconProps) {
  return (
    <svg {...iconProps(props)}>
      <path d="M9.5 14.5 14.5 9.5" />
      <path d="M8.2 17.2 6.7 18.7a3 3 0 0 1-4.2-4.2l2.3-2.3a3 3 0 0 1 4.2 0M15.8 6.8l1.5-1.5a3 3 0 0 1 4.2 4.2l-2.3 2.3a3 3 0 0 1-4.2 0" />
    </svg>
  );
}
