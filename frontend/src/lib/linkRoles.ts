import type { LinkRole } from "./types";

export const LINK_ROLES: { value: LinkRole; label: string }[] = [
  { value: "implements", label: "实现" },
  { value: "assumes", label: "假设" },
  { value: "validates", label: "验证" },
  { value: "caveat", label: "注意" },
  { value: "reference", label: "参考" },
];

export function linkRoleLabel(role: LinkRole): string {
  return LINK_ROLES.find((item) => item.value === role)?.label ?? "实现";
}
