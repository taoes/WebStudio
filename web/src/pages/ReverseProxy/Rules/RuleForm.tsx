import React, { useEffect, useState } from 'react';
import { Button, Checkbox, Dialog, Drawer, Input, InputNumber, MessagePlugin, Radio, Select, Switch, Table, Textarea } from 'tdesign-react';
import { AddIcon, ApplicationIcon } from 'tdesign-icons-react';
import { createRule, IpFilterMode, listGroups, RuleMode, RuleView, updateRule } from 'services/webservice';
import { useI18n } from 'i18n';
import { Field, Section } from './shared';
import SubRuleFields from './SubRuleFields';
import GroupDialog, { applyGroupChange, GroupChange } from './GroupDialog';
import { fromRuleDraft, newSubDraft, RuleDraft, splitLines, SubDraft, toRuleDraft, validateRuleDraft, validateSubDraft } from './draft';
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

/** 子规则编辑弹窗的状态：正在编辑的草稿、是否为默认规则、是否为新增（尚未加入列表）。 */
interface IEditing {
  /** 弹窗内编辑的草稿副本，确定后才写回规则草稿。 */
  draft: SubDraft;
  /** 是否为默认规则（没有名称、开关与前端地址）。 */
  isDefault: boolean;
  /** 是否为新增的子规则。 */
  isNew: boolean;
}

/** 转发规则表格的一行：默认规则或某条子规则。 */
interface IRuleRow {
  /** 表格行 key，默认规则固定为 default，子规则为 sub-uid。 */
  key: string;
  /** 是否为默认规则行。 */
  isDefault: boolean;
  /** 该行对应的子规则草稿（默认规则为 default_rule）。 */
  sub: SubDraft;
  /** 子规则序号，从 1 开始；默认规则行为 0。 */
  no: number;
}

/**
 * 新增 / 编辑 Web 服务规则的抽屉（宽度 33%，与端口转发、DDNS、SSL 表单保持一致）。
 * 表单按 “基础设置 / 访问控制 / 认证与第三方 / TCP 限速 / 转发规则” 分组，每组是一个带标题的边框区块，
 * 与 DDNS 任务表单的分组样式相同。简易模式只展示常用项；定制模式额外展示高级选项。
 * 表单校验先在前端完成常见的格式问题，其余错误以服务端返回的文案为准。
 */
export default function RuleForm({ visible, rule, onClose, onSaved }: IRuleFormProps) {
  const { t } = useI18n();
  const isEdit = Boolean(rule);
  // 每次打开抽屉时由父组件通过 key 重新挂载，因此草稿只在组件创建时初始化一次。
  const [draft, setDraft] = useState<RuleDraft>(() => toRuleDraft(rule));
  const [submitting, setSubmitting] = useState(false);
  // 子规则编辑弹窗的状态；为 null 时弹窗关闭。
  const [editing, setEditing] = useState<IEditing | null>(null);
  const custom = draft.mode === 'custom';

  /** 局部更新规则字段。 */
  const patch = (changes: Partial<RuleDraft>) => setDraft((prev) => ({ ...prev, ...changes }));

  /** 更新指定子规则（uid）的字段。 */
  const patchSub = (uid: number, changes: Partial<SubDraft>) =>
    setDraft((prev) => ({
      ...prev,
      sub_rules: prev.sub_rules.map((sub) => (sub.uid === uid ? { ...sub, ...changes } : sub)),
    }));

  /** 打开默认规则的编辑弹窗。 */
  const openDefault = () => setEditing({ draft: draft.default_rule, isDefault: true, isNew: false });

  /** 打开某条子规则的编辑弹窗。 */
  const openSub = (sub: SubDraft) => setEditing({ draft: sub, isDefault: false, isNew: false });

  /** 打开新增子规则的弹窗，确定后才加入列表。 */
  const openAdd = () => setEditing({ draft: newSubDraft(), isDefault: false, isNew: true });

  /**
   * 保存弹窗中的草稿：默认规则覆盖 default_rule，新增则追加到列表末尾，编辑则按 uid 替换。
   * 先做子规则自身的校验，错误时保持弹窗打开，便于用户修正。
   */
  const saveEditing = () => {
    if (!editing) {
      return;
    }
    const error = validateSubDraft(editing.draft, editing.isDefault);
    if (error) {
      MessagePlugin.error(error);
      return;
    }
    const { draft: edited, isDefault, isNew } = editing;
    setDraft((prev) => {
      if (isDefault) {
        return { ...prev, default_rule: edited };
      }
      if (isNew) {
        return { ...prev, sub_rules: [...prev.sub_rules, edited] };
      }
      return { ...prev, sub_rules: prev.sub_rules.map((sub) => (sub.uid === edited.uid ? edited : sub)) };
    });
    setEditing(null);
  };

  // 转发规则表格的数据：默认规则在第一行，其后为子规则。
  const ruleRows: IRuleRow[] = [
    { key: 'default', isDefault: true, sub: draft.default_rule, no: 0 },
    ...draft.sub_rules.map((sub, index) => ({ key: `sub-${sub.uid}`, isDefault: false, sub, no: index + 1 })),
  ];

  // 弹窗标题随正在编辑的对象变化。
  let editingTitle = '';
  if (editing) {
    editingTitle = editing.isDefault ? t('编辑默认规则') : t(editing.isNew ? '添加子规则' : '编辑子规则');
  }

  /** 删除子规则。 */
  const removeSub = (uid: number) => setDraft((prev) => ({ ...prev, sub_rules: prev.sub_rules.filter((sub) => sub.uid !== uid) }));

  /** 把 CorazaWAF 选项应用到所有子规则（包括默认规则），仅修改前端草稿。 */
  const applyCorazaToAll = () =>
    setDraft((prev) => ({
      ...prev,
      sub_rules: prev.sub_rules.map((sub) => ({ ...sub, corazawaf: prev.corazawaf })),
      default_rule: { ...prev.default_rule, corazawaf: prev.corazawaf },
    }));

  // 分组列表（来自服务配置），供子规则的分组下拉选择。分组管理弹窗中的变更通过 handleGroupsChanged 同步到这里。
  const [groups, setGroups] = useState<string[]>([]);
  const [groupsVisible, setGroupsVisible] = useState(false);
  useEffect(() => {
    listGroups()
      .then(setGroups)
      .catch((err) => MessagePlugin.error(err instanceof Error ? err.message : t('读取分组失败')));
  }, [t]);

  /**
   * 分组发生改名或删除后，同步更新草稿：列表、子规则、默认规则以及正在编辑的子规则弹窗。
   * 服务端已经改过已保存的规则，这里只是让未保存的草稿与之保持一致，避免保存时因引用了已删除的分组而失败。
   */
  const handleGroupsChanged = (list: string[], change?: GroupChange) => {
    setGroups(list);
    if (!change) {
      return;
    }
    setDraft((prev) => ({
      ...prev,
      sub_rules: prev.sub_rules.map((sub) => applyGroupChange(sub, change)),
      default_rule: applyGroupChange(prev.default_rule, change),
    }));
    setEditing((prev) => (prev ? { ...prev, draft: applyGroupChange(prev.draft, change) } : prev));
  };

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

  // 转发规则区块右上角的“添加子规则”按钮。
  const addSubButton = (
    <Button theme='primary' variant='outline' size='small' icon={<AddIcon />} onClick={openAdd}>
      {t('添加子规则')}
    </Button>
  );

  return (
    <Drawer
      header={t(isEdit ? '编辑 Web 服务规则' : '添加 Web 服务规则')}
      visible={visible}
      size='50%'
      onClose={onClose}
      onCancel={onClose}
      confirmBtn={{ content: t(isEdit ? '保存' : '添加'), theme: 'primary', loading: submitting }}
      cancelBtn={t('取消')}
      onConfirm={handleSubmit}
      closeOnOverlayClick={false}
      destroyOnClose
      className={Style.drawer}
    >
      <div className={Style.formBody}>
        <Section title={t('基础设置')}>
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

          <Field label={t('防火墙自动放行')} pending hint={t('需要系统权限，当前版本尚未实现')}>
            <Switch value={draft.firewall_auto_release} onChange={(value) => patch({ firewall_auto_release: value })} />
          </Field>

          <Field label='TLS' pending hint={t('证书选择尚未实现，当前版本仅保存开关')}>
            <Switch value={draft.tls_enabled} onChange={(value) => patch({ tls_enabled: value })} />
          </Field>
        </Section>

        <Section title={t('访问控制')}>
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

          <Field label={t('CorazaWAF')} pending>
            <div className={Style.inlineRow}>
              <Select
                value={draft.corazawaf}
                options={CORAZA_OPTIONS.map((value) => ({ label: t('无'), value }))}
                onChange={(value) => patch({ corazawaf: String(value) })}
              />
              <Button icon={<ApplicationIcon />} variant='outline' theme='warning' onClick={applyCorazaToAll}>
                {t('应用到所有子规则')}
              </Button>
            </div>
          </Field>
        </Section>

        {custom && (
          <Section title={t('认证与第三方')}>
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
          </Section>
        )}

        {custom && (
          <Section title={t('TCP限速设置')} pending>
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
          </Section>
        )}

        <Section title={t('转发规则')} action={addSubButton}>
          <Table
            rowKey='key'
            size='small'
            data={ruleRows}
            empty={t('暂无子规则，点击「添加子规则」开始配置')}
            columns={[
              {
                colKey: 'no',
                title: t('序号'),
                width: 72,
                cell: ({ row }) => (row.isDefault ? t('默认') : `No.${row.no}`),
              },
              {
                colKey: 'name',
                title: t('名称'),
                width: 120,
                cell: ({ row }) => (
                  <span className={Style.ellipsisCell}>{row.isDefault ? t('默认规则') : row.sub.name || t('未命名')}</span>
                ),
              },
              {
                colKey: 'group',
                title: t('分组'),
                width: 96,
                cell: ({ row }) => <span className={Style.ellipsisCell}>{row.sub.group || t('未分组')}</span>,
              },
              {
                colKey: 'frontend',
                title: t('前端地址'),
                cell: ({ row }) => (
                  <span className={Style.ellipsisCell}>
                    {row.isDefault ? '—' : splitLines(row.sub.frontend_text).join('，') || '—'}
                  </span>
                ),
              },
              {
                colKey: 'backend',
                title: t('后端地址'),
                cell: ({ row }) => (
                  <span className={Style.ellipsisCell}>
                    {splitLines(row.sub.backend_text).join('，') || (row.isDefault ? t('未设置，返回 404') : '—')}
                  </span>
                ),
              },
              {
                colKey: 'enabled',
                title: t('启用'),
                width: 72,
                cell: ({ row }) =>
                  row.isDefault ? (
                    '—'
                  ) : (
                    <Switch
                      size='small'
                      value={row.sub.enabled}
                      onChange={(value) => patchSub(row.sub.uid, { enabled: value })}
                    />
                  ),
              },
              {
                colKey: 'actions',
                title: t('操作'),
                width: 120,
                cell: ({ row }) => (
                  <div className={Style.inlineRow}>
                    <Button
                      variant='text'
                      theme='primary'
                      size='small'
                      onClick={() => (row.isDefault ? openDefault() : openSub(row.sub))}
                    >
                      {t('编辑')}
                    </Button>
                    {!row.isDefault && (
                      <Button variant='text' theme='danger' size='small' onClick={() => removeSub(row.sub.uid)}>
                        {t('删除')}
                      </Button>
                    )}
                  </div>
                ),
              },
            ]}
          />
        </Section>

        {/* 子规则的编辑与新增在弹窗中完成，确定后才写回规则草稿。 */}
        <Dialog
          header={editingTitle}
          visible={editing !== null}
          width={720}
          onClose={() => setEditing(null)}
          onCancel={() => setEditing(null)}
          confirmBtn={{ content: t('确定'), theme: 'primary' }}
          cancelBtn={t('取消')}
          onConfirm={saveEditing}
          closeOnOverlayClick={false}
          destroyOnClose
        >
          {editing && (
            <SubRuleFields
              sub={editing.draft}
              isDefault={editing.isDefault}
              groups={groups}
              onChange={(changes) =>
                setEditing((prev) => (prev ? { ...prev, draft: { ...prev.draft, ...changes } } : prev))
              }
              onManageGroups={() => setGroupsVisible(true)}
            />
          )}
        </Dialog>
        <GroupDialog visible={groupsVisible} onClose={() => setGroupsVisible(false)} onChanged={handleGroupsChanged} />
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
