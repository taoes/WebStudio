import React, { memo } from 'react';
import { Button, MessagePlugin, Tooltip } from 'tdesign-react';
import { BrowseIcon, CopyIcon } from 'tdesign-icons-react';
import { useI18n } from 'i18n';
import Style from './index.module.less';

/**
 * 复制文本到剪贴板。
 * 优先使用 navigator.clipboard；通过局域网 IP 以 HTTP 访问管理页面时该接口不可用（非安全上下文），
 * 此时回退到 execCommand('copy')。
 */
export async function copyToClipboard(text: string): Promise<boolean> {
  if (window.isSecureContext && navigator.clipboard) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // 权限被拒绝等情况下继续尝试回退方案
    }
  }
  const area = document.createElement('textarea');
  area.value = text;
  area.setAttribute('readonly', '');
  area.style.position = 'fixed';
  area.style.opacity = '0';
  document.body.appendChild(area);
  area.select();
  const ok = document.execCommand('copy');
  document.body.removeChild(area);
  return ok;
}

/**
 * 在新的浏览器标签页打开地址。noopener 防止新页面通过 window.opener 操作当前管理页面。
 */
export function openInNewTab(href: string): void {
  window.open(href, '_blank', 'noopener,noreferrer');
}

/** 当前管理页面的主机名，用于拼出本机监听端口的访问地址（如 192.168.1.2:8080）。 */
export function currentHost(): string {
  return window.location.hostname;
}

/**
 * 拼出 http 访问地址：端口为 80 时省略端口号。
 */
export function httpUrl(host: string, port: number | string): string {
  const portText = String(port).trim();
  return portText === '80' ? `http://${host}` : `http://${host}:${portText}`;
}

/** 地址展示组件的属性。 */
interface AddressLinkProps {
  /** 展示的文字，例如域名或 host:port。 */
  text: string;
  /** 复制的内容，缺省为 text。 */
  copyValue?: string;
  /** 打开的地址；为空时打开按钮置灰，例如通配符域名无法直接访问。 */
  href?: string;
}

/**
 * 地址展示：文字后紧跟“复制”与“在新标签页打开”两个小按钮。
 * 文字过长时省略，完整内容悬停可见。
 */
export default memo(({ text, copyValue, href }: AddressLinkProps) => {
  const { t } = useI18n();
  const value = copyValue ?? text;

  const handleCopy = async () => {
    const ok = await copyToClipboard(value);
    if (ok) {
      MessagePlugin.success(t('已复制'));
    } else {
      MessagePlugin.error(t('复制失败'));
    }
  };

  return (
    <span className={Style.wrap}>
      <Tooltip content={text}>
        <span className={Style.text}>{text || '-'}</span>
      </Tooltip>
      <Tooltip content={t('复制')}>
        <Button size='small' variant='text' shape='square' icon={<CopyIcon />} onClick={handleCopy} />
      </Tooltip>
      <Tooltip content={href ? t('在新标签页打开') : t('无法直接打开')}>
        <Button
          size='small'
          variant='text'
          shape='square'
          icon={<BrowseIcon />}
          disabled={!href}
          onClick={() => href && openInNewTab(href)}
        />
      </Tooltip>
    </span>
  );
});
