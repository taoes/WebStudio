import { useCallback, useEffect, useState } from 'react';
import { MessagePlugin } from 'tdesign-react';
import { getIpAccess, IpAccessMode, IpAccessState } from 'services/ipaccess';
import { useI18n } from 'i18n';

/** 访问模式的中文原文，展示时经 t() 翻译。 */
export const MODE_LABELS: Record<IpAccessMode, string> = {
  off: '关闭',
  whitelist: '白名单模式',
  blacklist: '黑名单模式',
};

/** IPv4 地址的校验规则：四段，每段 0-255。 */
const IPV4_PATTERN = /^(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)(\.(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)){3}$/;

/** IPv6 地址的粗略校验：只包含十六进制字符、冒号与点，并且含有冒号；精确合法性以服务端为准。 */
const LOOKS_LIKE_IPV6 = /^[0-9a-fA-F:.]+$/;

/**
 * 校验 IP 地址或网段（CIDR），支持 IPv4 与 IPv6。
 * 网段前缀长度：IPv4 为 0-32，IPv6 为 0-128；不带前缀表示单个地址。
 */
export const isValidIpOrCidr = (value: string): boolean => {
  const parts = value.split('/');
  if (parts.length > 2) {
    return false;
  }
  const [address, prefix] = parts;
  const isV4 = IPV4_PATTERN.test(address);
  const isV6 = !isV4 && address.includes(':') && LOOKS_LIKE_IPV6.test(address);
  if (!isV4 && !isV6) {
    return false;
  }
  if (prefix === undefined) {
    return true;
  }
  if (!/^\d{1,3}$/.test(prefix)) {
    return false;
  }
  const max = isV4 ? 32 : 128;
  return Number(prefix) <= max;
};

/**
 * 读取 IP 访问管理状态（模式、白名单、黑名单、当前客户端 IP）的通用 Hook。
 * 访问设置与两个名单页共用同一个接口，修改后调用 reload 刷新。
 */
export function useIpAccess() {
  const { t } = useI18n();
  const [state, setState] = useState<IpAccessState | null>(null);
  const [loading, setLoading] = useState(false);

  const reload = useCallback(async () => {
    setLoading(true);
    try {
      setState(await getIpAccess());
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('读取 IP 访问设置失败'));
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    reload();
  }, [reload]);

  return { state, loading, reload };
}
