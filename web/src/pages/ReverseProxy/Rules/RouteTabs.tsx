import React, { memo, useState } from 'react';
import { Tabs, Tag } from 'tdesign-react';
import { useI18n } from 'i18n';
import { RuleView, SubRuleSpec } from 'services/webservice';
import AddressLink, { httpUrl } from 'components/AddressLink';
import Style from './rules.module.less';

/** 默认规则页签的值，与子规则页签的下标（字符串）区分开。 */
const DEFAULT_TAB = 'default';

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

/** 详情中的一个分块：标题带数量，内容为空时显示提示。 */
function Section({
  title,
  count,
  empty,
  children,
}: {
  title: string;
  count: number;
  empty: string;
  children: React.ReactNode;
}) {
  return (
    <div className={Style.section}>
      <div className={Style.sectionTitle}>
        {title} · {count}
      </div>
      {count === 0 ? <span className={Style.hint}>{empty}</span> : <div className={Style.addrList}>{children}</div>}
    </div>
  );
}

/** 一条子规则的详情：启停、分组、前端域名与后端地址，域名与后端均可复制、打开。 */
function SubDetail({ rule, sub }: { rule: RuleView; sub: SubRuleSpec }) {
  const { t } = useI18n();
  return (
    <div className={Style.subDetail}>
      <div className={Style.metaRow}>
        <Tag size='small' variant='light' theme={sub.enabled ? 'success' : 'default'}>
          {sub.enabled ? t('启用') : t('停用')}
        </Tag>
        <Tag size='small' variant='outline'>
          {sub.group.trim() || t('未分组')}
        </Tag>
      </div>
      <Section title={t('域名')} count={sub.frontend_addrs.length} empty={t('暂无域名')}>
        {sub.frontend_addrs.map((domain, index) => (
          <AddressLink key={`${index}-${domain}`} text={domain} href={serviceHref(domain, rule.listen_port)} />
        ))}
      </Section>
      <Section title={t('后端地址')} count={sub.backend_addrs.length} empty={t('暂无后端地址')}>
        {sub.backend_addrs.map((backend, index) => (
          <AddressLink key={`${index}-${backend}`} text={backend} href={backendHref(backend)} />
        ))}
      </Section>
    </div>
  );
}

/** 默认规则的详情：未匹配的域名转发到这里的后端。 */
function DefaultDetail({ rule }: { rule: RuleView }) {
  const { t } = useI18n();
  const backends = rule.default_rule.backend_addrs.filter((backend) => backend.trim() !== '');
  return (
    <div className={Style.subDetail}>
      <div className={Style.metaRow}>
        <Tag size='small' variant='outline'>
          {rule.default_rule.group.trim() || t('未分组')}
        </Tag>
        <span className={Style.hint}>{t('未匹配的域名会转发到以下后端，未设置时返回 404')}</span>
      </div>
      <Section title={t('后端地址')} count={backends.length} empty={t('未设置')}>
        {backends.map((backend, index) => (
          <AddressLink key={`${index}-${backend}`} text={backend} href={backendHref(backend)} />
        ))}
      </Section>
    </div>
  );
}

/**
 * Web 服务规则的展开详情：每条子规则一个页签，最后是默认规则页签。
 * 页签标题显示名称（无名称时用首个域名），停用的子规则在标题后标注。
 */
export default memo(({ rule }: { rule: RuleView }) => {
  const { t } = useI18n();
  const subs = rule.sub_rules;
  const [active, setActive] = useState<string>(subs.length > 0 ? '0' : DEFAULT_TAB);

  return (
    <div className={Style.tabsWrap}>
      <Tabs value={active} onChange={(value) => setActive(String(value))}>
        {subs.map((sub, index) => {
          const label = sub.name || sub.frontend_addrs[0] || t('子规则 {n}', { n: index + 1 });
          return (
            <Tabs.TabPanel
              key={sub.id || index}
              value={String(index)}
              label={
                <span>
                  {label}
                  {!sub.enabled && <span className={Style.hint}> · {t('停用')}</span>}
                </span>
              }
            >
              <SubDetail rule={rule} sub={sub} />
            </Tabs.TabPanel>
          );
        })}
        <Tabs.TabPanel key={DEFAULT_TAB} value={DEFAULT_TAB} label={t('默认规则')}>
          <DefaultDetail rule={rule} />
        </Tabs.TabPanel>
      </Tabs>
    </div>
  );
});
