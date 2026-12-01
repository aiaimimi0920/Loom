// Recognizable brand SVG icons for hosted third-party platforms in the Account workspace and modal.

export function PlatformIcon({ platform, className = "hosted-platform-svg" }: { platform: string; className?: string }) {
  switch (platform.toLowerCase()) {
    case "github":
      return (
        <svg className={className} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M12 2C6.48 2 2 6.58 2 12.26c0 4.52 2.87 8.35 6.84 9.7.5.1.68-.22.68-.49 0-.24-.01-.88-.01-1.72-2.78.62-3.37-1.37-3.37-1.37-.45-1.18-1.11-1.5-1.11-1.5-.91-.64.07-.63.07-.63 1 .07 1.53 1.06 1.53 1.06.9 1.57 2.35 1.12 2.92.85.09-.67.35-1.12.63-1.38-2.22-.26-4.56-1.14-4.56-5.07 0-1.12.39-2.03 1.03-2.75-.1-.26-.45-1.3.1-2.71 0 0 .84-.28 2.75 1.05a9.3 9.3 0 0 1 5 0c1.91-1.33 2.75-1.05 2.75-1.05.55 1.41.2 2.45.1 2.71.64.72 1.03 1.63 1.03 2.75 0 3.94-2.34 4.8-4.57 5.06.36.32.68.94.68 1.9 0 1.37-.01 2.48-.01 2.82 0 .27.18.6.69.49A10.27 10.27 0 0 0 22 12.26C22 6.58 17.52 2 12 2Z" />
        </svg>
      );
    case "gitlab":
      return (
        <svg className={`${className} hosted-platform-svg--gitlab`} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="m22.65 14.39-2.13-6.56-2.16-6.63a.42.42 0 0 0-.8 0l-2.16 6.63H8.6L6.44 1.2a.42.42 0 0 0-.8 0L3.48 7.83 1.35 14.4a.84.84 0 0 0 .3.94L12 22.8l10.35-7.47a.84.84 0 0 0 .3-.94Z" />
        </svg>
      );
    case "gitee":
      return (
        <svg className={`${className} hosted-platform-svg--gitee`} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M12 2a10 10 0 1 0 10 10A10 10 0 0 0 12 2Zm4.9 11.2h-4.7a.7.7 0 0 1-.7-.7v-1.4a.7.7 0 0 1 .7-.7h6.1v3.6a4.8 4.8 0 0 1-4.8 4.8H9.2a3.2 3.2 0 0 1-3.2-3.2V9.2A3.2 3.2 0 0 1 9.2 6h7.7a.7.7 0 0 1 .7.7v1.4a.7.7 0 0 1-.7.7H9.5a.9.9 0 0 0-.9.9v4.6a.9.9 0 0 0 .9.9h4.6a2 2 0 0 0 2-2v-.1Z" />
        </svg>
      );
    case "feishu":
      return (
        <svg className={`${className} hosted-platform-svg--feishu`} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M4.5 5.2c4.2 1 8.6 3.7 11.4 7.3l4.6-2.8c.5-.3 1.1.2.9.8-1.4 4.8-5.2 8.7-10.2 9.8-4.3.9-7.5-1.1-8.2-3.5l5.4-1.7-4.7-9.1c-.2-.5.3-1 .8-.8Z" />
        </svg>
      );
    case "dingtalk":
      return (
        <svg className={`${className} hosted-platform-svg--dingtalk`} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M12 2a10 10 0 1 0 10 10A10 10 0 0 0 12 2Zm4.4 9.7-3.2 5.7h2.1l-4.5 3.6 1.2-3.6H9.8l1.6-3.7H8.1L6.8 6.4c3.9.9 8.8 2.6 9.6 5.3Z" />
        </svg>
      );
    case "wecom":
      return (
        <svg className={`${className} hosted-platform-svg--wecom`} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M9.5 4C5.4 4 2 6.9 2 10.5c0 2 1.1 3.8 2.8 5l-.7 2.4 2.5-1.3c.9.3 1.9.4 2.9.4 4.1 0 7.5-2.9 7.5-6.5S13.6 4 9.5 4Zm9.2 7.2c1.9 1 3.3 2.7 3.3 4.7 0 1.5-.8 2.8-2.1 3.7l.5 1.8-1.9-1c-.7.2-1.4.3-2.1.3-3.1 0-5.6-2-5.9-4.6 3.7-.3 6.8-2.2 8.2-4.9Z" />
        </svg>
      );
    case "notion":
      return (
        <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" aria-hidden="true">
          <rect x="4" y="3.5" width="16" height="17" rx="2.5" />
          <path d="M8.5 16.5v-9l7 9v-9" />
        </svg>
      );
    case "yuque":
      return (
        <svg className={`${className} hosted-platform-svg--yuque`} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M14.8 3.5c2.9 0 5.2 2.3 5.2 5.1 0 1.8-.9 3.4-2.4 4.3 1.1 1.6 1.2 3.8-.1 5.5-1.5 1.9-4.5 2.4-7.9 2.1l-4.6-.4 3.4-3.7c-1.8-1.9-2.2-5-.6-7.5L5.5 6.4l5.2.5c1.1-2 2.4-3.4 4.1-3.4Z" />
        </svg>
      );
    case "slack":
      return (
        <svg className={`${className} hosted-platform-svg--slack`} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M6 15a2 2 0 1 1-2-2h2v2Zm1 0a2 2 0 1 1 4 0v5a2 2 0 1 1-4 0v-5Zm2-9a2 2 0 1 1 2-2v2H9Zm0 1a2 2 0 1 1 0 4H4a2 2 0 1 1 0-4h5Zm9 2a2 2 0 1 1 2 2h-2V9Zm-1 0a2 2 0 1 1-4 0V4a2 2 0 1 1 4 0v5Zm-2 9a2 2 0 1 1-2 2v-2h2Zm0-1a2 2 0 1 1 0-4h5a2 2 0 1 1 0 4h-5Z" />
        </svg>
      );
    case "email":
      return (
        <svg className={`${className} hosted-platform-svg--email`} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" aria-hidden="true">
          <rect x="3" y="5" width="18" height="14" rx="2.5" />
          <path d="m3.5 7 8.5 6 8.5-6" />
        </svg>
      );
    case "google":
      return (
        <svg className={`${className} hosted-platform-svg--google`} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M21.35 11.1H12v2.9h5.35c-.25 1.4-1.05 2.55-2.25 3.35a7.3 7.3 0 0 1-10.85-6.35 7.3 7.3 0 0 1 11.8-5.75l2.15-2.15A10.3 10.3 0 1 0 12 22.3c5.45 0 9.6-3.85 9.6-9.8 0-.5-.08-.95-.25-1.4Z" />
        </svg>
      );
    case "jira":
      return (
        <svg className={`${className} hosted-platform-svg--jira`} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M11.6 2.5 3.5 10.6a.9.9 0 0 0 0 1.3l4.9 4.9 3.2 3.2a.9.9 0 0 0 1.3 0l8.1-8.1a.9.9 0 0 0 0-1.3L12.9 2.5a.9.9 0 0 0-1.3 0Zm.6 12-2.8-2.8 2.8-2.8 2.8 2.8-2.8 2.8Z" />
        </svg>
      );
    case "linear":
      return (
        <svg className={`${className} hosted-platform-svg--linear`} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M12 2a10 10 0 1 0 10 10A10 10 0 0 0 12 2Zm-6.8 11.8 5 5a7.9 7.9 0 0 1-5-5Zm1.4-3.1 7.7 7.7a8 8 0 0 1-2.5.6L5.8 13.2a8 8 0 0 1 .8-2.5Zm2.5-2.8 8 8a8 8 0 0 1-1.6 1.6l-8-8a8 8 0 0 1 1.6-1.6Z" />
        </svg>
      );
    case "cloudflare":
      return (
        <svg className={`${className} hosted-platform-svg--cloudflare`} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M17.5 17H6.2a4.2 4.2 0 0 1-.5-8.37A6 6 0 0 1 17.3 9.7a3.7 3.7 0 0 1 .2 7.3Z" />
        </svg>
      );
    case "aws":
      return (
        <svg className={`${className} hosted-platform-svg--aws`} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" aria-hidden="true">
          <path d="M4 15.5c4.5 3 11.5 3 16 0" />
          <path d="m17.5 14 2.8 1.4-1.3 2.8" />
          <path d="M7.5 11V7.5L10 11l2.5-3.5V11M15 7.5h3l-3 3.5h3" />
        </svg>
      );
    case "aliyun":
      return (
        <svg className={`${className} hosted-platform-svg--aliyun`} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true">
          <path d="M8 7H5a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2h3M16 7h3a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2h-3M9 12h6" />
        </svg>
      );
    case "bilibili":
      return (
        <svg className={`${className} hosted-platform-svg--bilibili`} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" aria-hidden="true">
          <rect x="3.5" y="7" width="17" height="12" rx="3" />
          <path d="m8 3.5 2.8 3.5M16 3.5 13.2 7M9 12v2M15 12v2" />
        </svg>
      );
    case "openai":
      return (
        <svg className={`${className} hosted-platform-svg--openai`} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden="true">
          <circle cx="12" cy="12" r="8.5" />
          <path d="m12 3.5 4.5 8-4.5 9-4.5-9 4.5-8ZM4.5 9.5h15M4.5 14.5h15" />
        </svg>
      );
    default:
      return (
        <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" aria-hidden="true">
          <rect x="4" y="4" width="16" height="16" rx="3.5" />
          <path d="M9 12h6M12 9v6" />
        </svg>
      );
  }
}
