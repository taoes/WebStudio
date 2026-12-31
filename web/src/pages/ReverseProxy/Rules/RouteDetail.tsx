import React, { memo } from 'react';
import { Table, Tag } from 'tdesign-react';
import CompactTable from 'components/CompactTable';
import { useI18n } from 'i18n';
import { RuleView } from 'services/webservice';
import AddressLink, { httpUrl } from 'components/AddressLink';
import Style from './rules.module.less';

/** 默认规则行的键，与子规则行的键区分开。 */
const DEFAULT_KEY = 'default';

/**
 * 域名的访问地址：通配符域名（如 *.example.com）无法直接打开，返回 undefined；
 * 其余按规则的监听端口拼出 http 地址。
 */
function serviceHref(domain: string, port: number): string | undefined {
  return domain.includes('*') ? undefined : httpUrl(domain, port);
}

/** 后端地址是 http(s) 完整地址时可以直接打开，否则返回 undefined。 */
function backendHref(backend: string): string | undefined {
  const value = backend.trim();
  return /^https?:\/\//i.test(value) ? value : undefined;
}

/** 表格行：一条子规则，或最后一行的默认规则（enabled 为 null，域名为空）。 */
interface DetailRow {
  key: string;
  isDefault: boolean;
  enabled: boolean | null;
  name: string;
  group: string;
  domains: string[];
  backends: string[];
}

/**
 * Web 服务规则的展开详情：紧凑的子表格，每条子规则一行，最后一行是默认规则（未匹配的域名）。
 * 域名与后端地址每项占一行，均可复制、在新标签页打开。
 */
export default memo(({ rule }: { rule: RuleView }) => {
  const { t } = useI18n();

  const rows: DetailRow[] = [
    ...rule.sub_rules.map((sub, index) => ({
      key: sub.id || `sub-${index}`,
      isDefault: false,
      enabled: sub.enabled,
      name: sub.name,
      group: sub.group,
      domains: sub.frontend_addrs,
      backends: sub.backend_addrs,
    })),
    {
      key: DEFAULT_KEY,
      isDefault: true,
      enabled: null,
      name: '',
      group: rule.default_rule.group,
      domains: [],
      backends: rule.default_rule.backend_addrs,
    },
  ];

  return (
          <Table
        rowKey='key'
        bordered
        hover
        resizable
        data={rows}
        columns={[
          {
            colKey: 'enabled',
            title: t('状态'),
            width: 72,
            cell: ({ row }) => {
              if (row.enabled === null) {
                return <Tag size='small' variant='outline'>{t('默认')}</Tag>;
              }
              return (
                <Tag size='small' variant='light' theme={row.enabled ? 'success' : 'default'}>
                  {row.enabled ? t('启用') : t('停用')}
                </Tag>
              );
            },
          },
          {
            colKey: 'name',
            title: t('名称'),
            width: 150,
            cell: ({ row }) => (row.isDefault ? t('默认规则') : row.name || t('未命名子规则')),
          },
          {
            colKey: 'group',
            title: t('分组'),
            width: 110,
            cell: ({ row }) => (
              <span>
                {row.group.trim() || t('未分组')}
              </span>
            ),
          },
          {
            colKey: 'domains',
            title: t('域名'),
            minWidth: 220,
            cell: ({ row }) => {
              if (row.isDefault) {
                return <span className={Style.hint}>{t('未匹配的域名')}</span>;
              }
              if (row.domains.length === 0) {
                return <span className={Style.hint}>{t('暂无域名')}</span>;
              }
              return (
                <div className={Style.addrStack}>
                  {row.domains.map((domain, index) => (
                    <AddressLink
                      key={`${index}-${domain}`}
                      text={domain}
                      href={serviceHref(domain, rule.listen_port)}
                    />
                  ))}
                </div>
              );
            },
          },
          {
            colKey: 'backends',
            title: t('后端地址'),
            minWidth: 260,
            cell: ({ row }) => {
              const backends = row.backends.filter((backend) => backend.trim() !== '');
              if (backends.length === 0) {
                return <span className={Style.hint}>{row.isDefault ? t('未设置') : t('暂无后端地址')}</span>;
              }
              return (
                <div className={Style.addrStack}>
                  {backends.map((backend, index) => (
                    <AddressLink key={`${index}-${backend}`} text={backend} href={backendHref(backend)} />
                  ))}
                </div>
              );
            },
          },
        ]}
      />
  );
});
