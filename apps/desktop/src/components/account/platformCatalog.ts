// Preset platform definitions and adaptive field schemas for third-party account hosting.
import type { HostedAuthMode } from "../../services/hostedAccounts";

export type PlatformGroupId = "collab" | "dev" | "cloud";

export interface PlatformFieldSpec {
  key: string;
  labelKey: string;
  secret?: boolean;
  multiline?: boolean;
  required?: boolean;
}

export interface PlatformPreset {
  id: string;
  group: PlatformGroupId;
  nameKey: string;
  defaultEndpointUrl: string;
  authMode: HostedAuthMode;
  keywords: readonly string[];
  fields: readonly PlatformFieldSpec[];
}

export const PLATFORM_GROUPS: ReadonlyArray<{ id: PlatformGroupId; labelKey: string }> = [
  { id: "collab", labelKey: "account.vault.dialog.groupCollab" },
  { id: "dev", labelKey: "account.vault.dialog.groupDev" },
  { id: "cloud", labelKey: "account.vault.dialog.groupCloud" },
];

export const PLATFORM_PRESETS: readonly PlatformPreset[] = [
  {
    id: "feishu",
    group: "collab",
    nameKey: "account.vault.platform.feishu",
    defaultEndpointUrl: "https://open.feishu.cn",
    authMode: "preset",
    keywords: ["feishu", "lark"],
    fields: [
      { key: "appId", labelKey: "account.vault.field.appId", required: true },
      { key: "appSecret", labelKey: "account.vault.field.appSecret", secret: true, required: true },
    ],
  },
  {
    id: "dingtalk",
    group: "collab",
    nameKey: "account.vault.platform.dingtalk",
    defaultEndpointUrl: "https://open.dingtalk.com",
    authMode: "preset",
    keywords: ["dingtalk", "dingding"],
    fields: [
      { key: "appId", labelKey: "account.vault.field.appId", required: true },
      { key: "appSecret", labelKey: "account.vault.field.appSecret", secret: true, required: true },
    ],
  },
  {
    id: "wecom",
    group: "collab",
    nameKey: "account.vault.platform.wecom",
    defaultEndpointUrl: "https://work.weixin.qq.com",
    authMode: "preset",
    keywords: ["wecom", "wxwork", "wechat"],
    fields: [
      { key: "corpId", labelKey: "account.vault.field.corpId", required: true },
      { key: "agentId", labelKey: "account.vault.field.agentId" },
      { key: "appSecret", labelKey: "account.vault.field.appSecret", secret: true, required: true },
    ],
  },
  {
    id: "notion",
    group: "collab",
    nameKey: "account.vault.platform.notion",
    defaultEndpointUrl: "https://api.notion.com",
    authMode: "api_key",
    keywords: ["notion", "wiki"],
    fields: [{ key: "token", labelKey: "account.vault.field.token", secret: true, required: true }],
  },
  {
    id: "yuque",
    group: "collab",
    nameKey: "account.vault.platform.yuque",
    defaultEndpointUrl: "https://www.yuque.com",
    authMode: "api_key",
    keywords: ["yuque", "docs"],
    fields: [
      { key: "username", labelKey: "account.vault.field.username" },
      { key: "token", labelKey: "account.vault.field.token", secret: true, required: true },
    ],
  },
  {
    id: "slack",
    group: "collab",
    nameKey: "account.vault.platform.slack",
    defaultEndpointUrl: "https://slack.com",
    authMode: "api_key",
    keywords: ["slack", "bot"],
    fields: [{ key: "token", labelKey: "account.vault.field.botToken", secret: true, required: true }],
  },
  {
    id: "email",
    group: "collab",
    nameKey: "account.vault.platform.email",
    defaultEndpointUrl: "https://mail.example.com",
    authMode: "password",
    keywords: ["email", "imap", "smtp", "mail"],
    fields: [
      { key: "email", labelKey: "account.vault.field.email", required: true },
      { key: "password", labelKey: "account.vault.field.password", secret: true, required: true },
      { key: "imapHost", labelKey: "account.vault.field.imapHost" },
    ],
  },
  {
    id: "google",
    group: "collab",
    nameKey: "account.vault.platform.google",
    defaultEndpointUrl: "https://accounts.google.com",
    authMode: "password",
    keywords: ["google", "gmail", "workspace"],
    fields: [
      { key: "email", labelKey: "account.vault.field.email", required: true },
      { key: "password", labelKey: "account.vault.field.password", secret: true, required: true },
      { key: "totpSecret", labelKey: "account.vault.field.totpSecret", secret: true },
    ],
  },
  {
    id: "github",
    group: "dev",
    nameKey: "account.vault.platform.github",
    defaultEndpointUrl: "https://github.com",
    authMode: "api_key",
    keywords: ["github", "git", "gh"],
    fields: [
      { key: "username", labelKey: "account.vault.field.username" },
      { key: "token", labelKey: "account.vault.field.token", secret: true, required: true },
    ],
  },
  {
    id: "gitlab",
    group: "dev",
    nameKey: "account.vault.platform.gitlab",
    defaultEndpointUrl: "https://gitlab.com",
    authMode: "api_key",
    keywords: ["gitlab", "git"],
    fields: [
      { key: "username", labelKey: "account.vault.field.username" },
      { key: "token", labelKey: "account.vault.field.token", secret: true, required: true },
    ],
  },
  {
    id: "gitee",
    group: "dev",
    nameKey: "account.vault.platform.gitee",
    defaultEndpointUrl: "https://gitee.com",
    authMode: "api_key",
    keywords: ["gitee", "git"],
    fields: [
      { key: "username", labelKey: "account.vault.field.username" },
      { key: "token", labelKey: "account.vault.field.token", secret: true, required: true },
    ],
  },
  {
    id: "jira",
    group: "dev",
    nameKey: "account.vault.platform.jira",
    defaultEndpointUrl: "https://id.atlassian.com",
    authMode: "api_key",
    keywords: ["jira", "confluence", "atlassian"],
    fields: [
      { key: "email", labelKey: "account.vault.field.email", required: true },
      { key: "token", labelKey: "account.vault.field.token", secret: true, required: true },
    ],
  },
  {
    id: "linear",
    group: "dev",
    nameKey: "account.vault.platform.linear",
    defaultEndpointUrl: "https://linear.app",
    authMode: "api_key",
    keywords: ["linear", "issue"],
    fields: [{ key: "token", labelKey: "account.vault.field.token", secret: true, required: true }],
  },
  {
    id: "cloudflare",
    group: "cloud",
    nameKey: "account.vault.platform.cloudflare",
    defaultEndpointUrl: "https://dash.cloudflare.com",
    authMode: "api_key",
    keywords: ["cloudflare", "cf", "workers"],
    fields: [
      { key: "account", labelKey: "account.vault.field.accountId" },
      { key: "token", labelKey: "account.vault.field.token", secret: true, required: true },
    ],
  },
  {
    id: "aws",
    group: "cloud",
    nameKey: "account.vault.platform.aws",
    defaultEndpointUrl: "https://console.aws.amazon.com",
    authMode: "preset",
    keywords: ["aws", "amazon", "s3"],
    fields: [
      { key: "accessKeyId", labelKey: "account.vault.field.accessKeyId", required: true },
      { key: "secretAccessKey", labelKey: "account.vault.field.secretAccessKey", secret: true, required: true },
      { key: "region", labelKey: "account.vault.field.region" },
    ],
  },
  {
    id: "aliyun",
    group: "cloud",
    nameKey: "account.vault.platform.aliyun",
    defaultEndpointUrl: "https://home.console.aliyun.com",
    authMode: "preset",
    keywords: ["aliyun", "alibaba", "oss"],
    fields: [
      { key: "accessKeyId", labelKey: "account.vault.field.accessKeyId", required: true },
      { key: "secretAccessKey", labelKey: "account.vault.field.secretAccessKey", secret: true, required: true },
      { key: "region", labelKey: "account.vault.field.region" },
    ],
  },
  {
    id: "bilibili",
    group: "cloud",
    nameKey: "account.vault.platform.bilibili",
    defaultEndpointUrl: "https://member.bilibili.com",
    authMode: "cookie",
    keywords: ["bilibili", "bili"],
    fields: [
      { key: "username", labelKey: "account.vault.field.username" },
      { key: "cookie", labelKey: "account.vault.field.cookie", secret: true, multiline: true, required: true },
    ],
  },
  {
    id: "openai",
    group: "cloud",
    nameKey: "account.vault.platform.openai",
    defaultEndpointUrl: "https://api.openai.com/v1",
    authMode: "api_key",
    keywords: ["openai", "anthropic", "claude", "llm"],
    fields: [{ key: "token", labelKey: "account.vault.field.token", secret: true, required: true }],
  },
];

export type CustomThreeMode = "password" | "api_key" | "cookie";

export const CUSTOM_MODE_FIELDS: Readonly<Record<CustomThreeMode, readonly PlatformFieldSpec[]>> = {
  password: [
    { key: "username", labelKey: "account.vault.field.username", required: true },
    { key: "password", labelKey: "account.vault.field.password", secret: true, required: true },
    { key: "totpSecret", labelKey: "account.vault.field.totpSecret", secret: true },
  ],
  api_key: [
    { key: "headerName", labelKey: "account.vault.field.headerName" },
    { key: "token", labelKey: "account.vault.field.token", secret: true, required: true },
  ],
  cookie: [
    { key: "cookie", labelKey: "account.vault.field.cookie", secret: true, multiline: true, required: true },
  ],
};

export function findPlatformPreset(platformId: string): PlatformPreset | undefined {
  return PLATFORM_PRESETS.find((preset) => preset.id === platformId.toLowerCase());
}
