import React, { useState } from 'react';
import { Button, Checkbox, Collapse, Drawer, Input, InputNumber, MessagePlugin, Radio, Select, Switch, Textarea } from 'tdesign-react';
import { AddIcon, DeleteIcon } from 'tdesign-icons-react';
import { createRule, defaultRuleSpec, IpFilterMode, RuleMode, RuleView, updateRule } from 'services/webservice';
import { useI18n } from 'i18n';
import { Field, PendingTag } from './shared';
import SubRuleFields from './SubRuleFields';
import { fromRuleDraft, newSubDraft, RuleDraft, SubDraft, toRuleDraft, validateRuleDraft } from './draft';
import Style from './rules.module.less';

interface IRuleFormProps {
  /** 是否显示抽屉。 */
  visible: boolean;
  /** 编辑的规则；为 undefined 时表示新增。 */
  rule?: RuleView;
  /** 关闭抽屉（取消或保存成功后调用）。 */
  onClose: () => void;
  /** 保存成功后回调，父组件据此刷新列表。 */
  onSaved: () => void;
}

/** 限速开关打开时的默认值（KB/s），开关关闭时值为 0。 */
const DEFAULT_RATE_KBPS = 1024;
/** 单 IP 连接数限制开关打开时的默认值。 */
const DEFAULT_IP_CONNS = 50;
/** CorazaWAF 下拉的选项。目前没有可用的规则集，仅提供“无”。 */
const CORAZA_OPTIONS = ['none'];

/**
 * 新增 / 编辑 Web 服务规则的抽屉（宽度 33%，与端口转发、DDNS、SSL 表单保持一致）。
 * 简易模式展示名称、开关、监听、端口、IP 过滤、默认规则与子规则；
 * 定制模式额外展示监听地址、请求头大小、404 限制、认证、第三方与限速等字段。
 * 表单校验先在前端完成常见的格式问题，其余错误以服务端返回的文案为准。
 */
export default function RuleForm({ visible, rule, onClose, onSaved }: IRuleFormProps) {
  const { t } = useI18n();
  const isEdit = Boolean(rule);
  // 每次打开抽屉时由父组件通过 key 重新挂载，因此草稿只在组件创建时初始化一次。
  const [draft, setDraft] = useState<RuleDraft>(() => toRuleDraft(rule));
  const [submitting, setSubmitting] = useState(false);
  // 子规则面板的展开状态，默认展开默认规则与全部子规则。
  const [expanded, setExpanded] = useState<string[]>(['default']);
  const custom = draft.mode === 'custom';

  /** 局部更新规则字段。 */
  const patch = (changes: Partial<RuleDraft>) => setDraft((prev) => ({ ...prev, ...changes }));

  /** 更新指定子规则（uid）的字段。 */
  const patchSub = (uid: number, changes: Partial<SubDraft>) =>
    setDraft((prev) => ({
      ...prev,
      sub_rules: prev.sub_rules.map((sub) => (sub.uid === uid ? { ...sub, ...changes } : sub)),
    }));

  /** 更新默认规则的字段。 */
  const patchDefault = (changes: Partial<SubDraft>) =>
    setDraft((prev) => ({ ...prev, default_rule: { ...prev.default_rule, ...changes } }));

  /** 新增一个子规则并展开它。 */
  const addSub = () => {
    const sub = newSubDraft();
    setDraft((prev) => ({ ...prev, sub_rules: [...prev.sub_rules, sub] }));
    setExpanded((prev) => [...prev, `sub-${sub.uid}`]);
  };

  /** 删除子规则。 */
  const removeSub = (uid: number) => setDraft((prev) => ({ ...prev, sub_rules: prev.sub_rules.filter((sub) => sub.uid !== uid) }));

  /** 把 CorazaWAF 选项应用到所有子规则（包括默认规则），仅修改前端草稿。 */
  const applyCorazaToAll = () =>
    setDraft((prev) => ({
      ...prev,
      sub_rules: prev.sub_rules.map((sub) => ({ ...sub, corazawaf: prev.corazawaf })),
      default_rule: { ...prev.default_rule, corazawaf: prev.corazawaf },
    }));

  // 已有分组名（去重），供子规则的分组下拉选择。
  const groups = Array.from(
    new Set([...draft.sub_rules.map((sub) => sub.group), draft.default_rule.group].filter((group) => group.trim() !== '')),
  );

  // 监听类型的全选与半选状态。
  const allListen = draft.listen_ipv4 && draft.listen_ipv6;
  const someListen = draft.listen_ipv4 || draft.listen_ipv6;

  /** 提交：校验、转换为接口结构，然后新增或修改。 */
  const handleSubmit = async () => {
    const error = validateRuleDraft(draft);
    if (error) {
      MessagePlugin.error(error);
      return;
    }
    setSubmitting(true);
    try {
      const payload = fromRuleDraft(draft);
      if (rule) {
        await updateRule(rule.id, payload);
      } else {
        await createRule(payload);
      }
      MessagePlugin.success(t(isEdit ? '规则已保存' : '规则已添加'));
      onSaved();
      onClose();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('保存规则失败'));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Drawer
      header={t(isEdit ? '编辑 Web 服务规则' : '添加 Web 服务规则')}
      visible={visible}
      size='33%'
      confirmBtn={{ content: t(isEdit ? '保存' : '添加'), loading: submitting }}
      cancelBtn={t('取消')}
      onConfirm={handleSubmit}
      onClose={onClose}
      closeOnOverlayClick={false}
      destroyOnClose
    >
      {/* 抽屉宽度只有视口的 33%，子规则嵌套后控件很窄，因此由 formBody 作为容器，窄时改为标签在上。 */}
      <div className={Style.formBody}>
        <Field label={t('Web服务规则名称')}>
          <Input value={draft.name} placeholder={t('可留空')} onChange={(value) => patch({ name: value })} />
        </Field>

        <Field label={t('规则开关')}>
          <Switch value={draft.enabled} onChange={(value) => patch({ enabled: value })} />
        </Field>

        <Field label={t('操作模式')}>
          <Radio.Group value={draft.mode} onChange={(value) => patch({ mode: value as RuleMode })}>
            <Radio value='simple'>{t('简易模式')}</Radio>
            <Radio value='custom'>{t('定制模式')}</Radio>
          </Radio.Group>
        </Field>

        <Field label={t('监听类型')}>
          <div className={Style.inlineRow}>
            <Checkbox
              checked={allListen}
              indeterminate={someListen && !allListen}
              onChange={(checked) => patch({ listen_ipv4: checked, listen_ipv6: checked })}
            >
              {t('全选')}
            </Checkbox>
            <Checkbox checked={draft.listen_ipv4} onChange={(checked) => patch({ listen_ipv4: checked })}>
              IPv4
            </Checkbox>
            <Checkbox checked={draft.listen_ipv6} onChange={(checked) => patch({ listen_ipv6: checked })}>
              IPv6
            </Checkbox>
          </div>
        </Field>

        {custom && (
          <Field label={t('监听地址')} hint={t('没有特殊需求留空即可，填写后地址族需与监听类型一致')}>
            <Input
              value={draft.listen_addr}
              placeholder={t('没有特殊需求留空即可')}
              onChange={(value) => patch({ listen_addr: value })}
            />
          </Field>
        )}

        <Field label={t('监听端口')}>
          <InputNumber
            value={draft.listen_port}
            min={1}
            max={65535}
            onChange={(value) => patch({ listen_port: Number(value) || 0 })}
          />
        </Field>

        <Field label={t('IP 过滤规则')} hint={t('优先级高于子规则中的IP过滤规则，不从header识别访问IP')}>
          <Select
            value={draft.ip_filter_mode}
            options={[
              { label: t('禁用'), value: 'disabled' },
              { label: t('白名单'), value: 'whitelist' },
              { label: t('黑名单'), value: 'blacklist' },
            ]}
            onChange={(value) => patch({ ip_filter_mode: value as IpFilterMode })}
          />
        </Field>

        {draft.ip_filter_mode !== 'disabled' && (
          <Field label={t('IP 列表')} hint={t('每行一个 IP 或 CIDR 网段，例如 10.0.0.0/8')}>
            <Textarea
              value={draft.ip_filter_text}
              autosize={{ minRows: 2, maxRows: 5 }}
              onChange={(value) => patch({ ip_filter_text: value })}
            />
          </Field>
        )}

        {custom && (
          <>
            <Field label={t('最大请求头大小')} hint={t('单位 KB，最小 32KB，最大 10240KB')}>
              <InputNumber
                value={draft.max_header_kb}
                min={32}
                max={10240}
                onChange={(value) => patch({ max_header_kb: Number(value) || 0 })}
              />
            </Field>

            <Field label={t('单IP连续404限制')} pending hint={t('单 IP 连续 404 访问超过此值会被加入全局内存黑名单，0 表示不限')}>
              <InputNumber
                value={draft.max_404_per_ip}
                min={0}
                onChange={(value) => patch({ max_404_per_ip: Number(value) || 0 })}
              />
            </Field>

            <Field label={t('单IPCoraza拦截限制')} pending hint={t('单 IP 被拦截次数超过此值会被加入全局黑名单，0 表示无限制')}>
              <InputNumber
                value={draft.coraza_block_limit_per_ip}
                min={0}
                disabled={draft.corazawaf === 'none'}
                onChange={(value) => patch({ coraza_block_limit_per_ip: Number(value) || 0 })}
              />
            </Field>
          </>
        )}

        <Field label={t('防火墙自动放行')} pending hint={t('需要系统权限，当前版本尚未实现')}>
          <Switch value={draft.firewall_auto_release} onChange={(value) => patch({ firewall_auto_release: value })} />
        </Field>

        <Field label='TLS' pending hint={t('证书选择尚未实现，当前版本仅保存开关')}>
          <Switch value={draft.tls_enabled} onChange={(value) => patch({ tls_enabled: value })} />
        </Field>

        {custom && (
          <>
            <Field label={t('规则全局认证设置')} hint={t('每行一条，格式为 用户名:密码；子规则开启「基本认证」时使用这里的账号')}>
              <Textarea
                value={draft.auth_text}
                placeholder='user:password'
                autosize={{ minRows: 2, maxRows: 5 }}
                onChange={(value) => patch({ auth_text: value })}
              />
            </Field>

            <Field label={t('允许所有第三方用户')} pending>
              <Switch
                value={draft.allow_all_third_party}
                onChange={(value) => patch({ allow_all_third_party: value })}
              />
            </Field>

            <Field label={t('允许的第三方账户')} pending hint={t('若开启「允许所有第三方用户」，此处不需要选择')}>
              <Select
                multiple
                creatable
                filterable
                value={draft.third_party_accounts}
                placeholder={t('请选择')}
                options={draft.third_party_accounts.map((account) => ({ label: account, value: account }))}
                onChange={(value) => patch({ third_party_accounts: (value as string[]) ?? [] })}
              />
            </Field>

            <Field label={t('允许第三方登录跳过二次验证')} pending>
              <Switch
                value={draft.allow_third_party_skip_2fa}
                onChange={(value) => patch({ allow_third_party_skip_2fa: value })}
              />
            </Field>
          </>
        )}

        <Field label={t('CorazaWAF')} pending>
          <div className={Style.inlineRow}>
            <Select
              value={draft.corazawaf}
              options={CORAZA_OPTIONS.map((value) => ({ label: t('无'), value }))}
              onChange={(value) => patch({ corazawaf: String(value) })}
            />
            <Button variant='outline' theme='warning' onClick={applyCorazaToAll}>
              {t('应用到所有子规则')}
            </Button>
          </div>
        </Field>

        {custom && (
          <div className={Style.section}>
            <div className={Style.sectionTitle}>
              {t('TCP限速设置')} <PendingTag />
            </div>
            <RateGroup
              title={t('规则限速')}
              sendLabel={t('发送速度限制')}
              recvLabel={t('接收速度限制')}
              send={draft.rate_limit.rule_send_kbps}
              recv={draft.rate_limit.rule_recv_kbps}
              onSend={(value) => patch({ rate_limit: { ...draft.rate_limit, rule_send_kbps: value } })}
              onRecv={(value) => patch({ rate_limit: { ...draft.rate_limit, rule_recv_kbps: value } })}
            />
            <RateGroup
              title={t('单连接限速')}
              sendLabel={t('发送速度限制')}
              recvLabel={t('接收速度限制')}
              send={draft.rate_limit.conn_send_kbps}
              recv={draft.rate_limit.conn_recv_kbps}
              onSend={(value) => patch({ rate_limit: { ...draft.rate_limit, conn_send_kbps: value } })}
              onRecv={(value) => patch({ rate_limit: { ...draft.rate_limit, conn_recv_kbps: value } })}
            />
            <RateGroup
              title={t('单IP限速')}
              sendLabel={t('发送速度限制')}
              recvLabel={t('接收速度限制')}
              send={draft.rate_limit.ip_send_kbps}
              recv={draft.rate_limit.ip_recv_kbps}
              onSend={(value) => patch({ rate_limit: { ...draft.rate_limit, ip_send_kbps: value } })}
              onRecv={(value) => patch({ rate_limit: { ...draft.rate_limit, ip_recv_kbps: value } })}
            />
            <div className={Style.rateBox}>
              <RateSwitch
                label={t('单IP连接数限制')}
                value={draft.rate_limit.ip_max_conns}
                defaultValue={DEFAULT_IP_CONNS}
                unit=''
                onChange={(value) => patch({ rate_limit: { ...draft.rate_limit, ip_max_conns: value } })}
              />
            </div>
          </div>
        )}

        <Collapse
          value={expanded}
          onChange={(value) => setExpanded(value as string[])}
          expandMutex={false}
          className={Style.collapse}
        >
          <Collapse.Panel value='default' header={t('默认规则')}>
            <SubRuleFields
              sub={draft.default_rule}
              isDefault
              groups={groups}
              onChange={patchDefault}
            />
          </Collapse.Panel>
        </Collapse>

        <div className={Style.subHeader}>{t('子规则列表')}</div>
        <Collapse
          value={expanded}
          onChange={(value) => setExpanded(value as string[])}
          expandMutex={false}
          className={Style.collapse}
        >
          {draft.sub_rules.map((sub, index) => (
            <Collapse.Panel
              key={sub.uid}
              value={`sub-${sub.uid}`}
              header={`No.${index + 1} [${sub.name || t('未命名')}]`}
            >
              <SubRuleFields sub={sub} groups={groups} onChange={(changes) => patchSub(sub.uid, changes)} />
              <div className={Style.subActions}>
                <Button theme='danger' variant='outline' icon={<DeleteIcon />} onClick={() => removeSub(sub.uid)}>
                  {t('删除')}
                </Button>
              </div>
            </Collapse.Panel>
          ))}
        </Collapse>
        <div className={Style.addSub}>
          <Button theme='primary' icon={<AddIcon />} onClick={addSub}>
            {t('添加子规则')}
          </Button>
        </div>
      </div>
    </Drawer>
  );
}

/**
 * 一组限速项（发送、接收），标题下两行，每行是开关加数值。
 * 限速设置尚未生效，整体标记由父组件的 TCP 限速标题统一展示。
 */
function RateGroup({
  title,
  sendLabel,
  recvLabel,
  send,
  recv,
  onSend,
  onRecv,
}: {
  title: string;
  sendLabel: string;
  recvLabel: string;
  send: number;
  recv: number;
  onSend: (value: number) => void;
  onRecv: (value: number) => void;
}) {
  return (
    <div className={Style.rateBox}>
      <div className={Style.rateTitle}>{title}</div>
      <RateSwitch label={sendLabel} value={send} defaultValue={DEFAULT_RATE_KBPS} unit='KB/s' onChange={onSend} />
      <RateSwitch label={recvLabel} value={recv} defaultValue={DEFAULT_RATE_KBPS} unit='KB/s' onChange={onRecv} />
    </div>
  );
}

/**
 * 限速的一行：开关加数值。开关关闭时值为 0（不限速）；打开时使用默认值。
 */
function RateSwitch({
  label,
  value,
  defaultValue,
  unit,
  onChange,
}: {
  label: string;
  value: number;
  defaultValue: number;
  unit: string;
  onChange: (value: number) => void;
}) {
  const { t } = useI18n();
  const on = value > 0;
  return (
    <div className={Style.rateRow}>
      <span className={Style.rateLabel}>{label}</span>
      <Switch
        size='small'
        value={on}
        customValue={[t('开启'), t('关闭')]}
        onChange={(checked) => onChange(checked ? defaultValue : 0)}
      />
      <InputNumber
        size='small'
        min={1}
        disabled={!on}
        value={on ? value : undefined}
        onChange={(next) => onChange(Number(next) || 0)}
      />
      {unit && <span className={Style.rateUnit}>{unit}</span>}
    </div>
  );
}
