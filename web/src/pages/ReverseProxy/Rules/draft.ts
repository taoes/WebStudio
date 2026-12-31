import {
  defaultRuleSpec,
  defaultSubRuleSpec,
  RuleSpec,
  RuleView,
  SubRuleSpec,
} from 'services/webservice';
import { t } from 'i18n';

/**
 * 表单草稿与接口结构之间的转换、以及提交前的校验。
 *
 * 表单中“每行一条”的文本框（前端地址、后端地址、IP 列表、认证信息）在草稿里保存为原始文本，
 * 只在提交时拆分为数组。若直接保存为数组再 join 回文本，用户按回车时末尾的空行会被过滤掉，
 * 光标与换行都会丢失，因此草稿必须保留原始文本。
 */

/** 子规则的表单草稿：文本框保存原始文本，uid 仅用于界面 key，不提交。 */
export interface SubDraft extends Omit<SubRuleSpec, 'frontend_addrs' | 'backend_addrs'> {
  /** 界面唯一标识，新增与删除子规则时保持稳定。 */
  uid: number;
  /** 前端地址的原始文本，每行一个。 */
  frontend_text: string;
  /** 后端地址的原始文本，每行一个。 */
  backend_text: string;
}

/** 规则的表单草稿。 */
export interface RuleDraft extends Omit<RuleSpec, 'ip_filter_list' | 'auth_lines' | 'sub_rules' | 'default_rule'> {
  /** IP 过滤列表的原始文本，每行一条。 */
  ip_filter_text: string;
  /** 规则全局认证设置的原始文本，每行一条“用户名:密码”。 */
  auth_text: string;
  /** 子规则草稿列表。 */
  sub_rules: SubDraft[];
  /** 默认规则草稿。 */
  default_rule: SubDraft;
}

/** 子规则草稿的 uid 计数器，仅需在当前页面内唯一。 */
let uidSeed = 0;

/** 生成新的子规则 uid。 */
export function nextUid(): number {
  uidSeed += 1;
  return uidSeed;
}

/** 把子规则接口结构转换为草稿。 */
export function toSubDraft(sub: SubRuleSpec): SubDraft {
  const { frontend_addrs, backend_addrs, ...rest } = sub;
  return {
    ...rest,
    uid: nextUid(),
    frontend_text: frontend_addrs.join('\n'),
    backend_text: backend_addrs.join('\n'),
  };
}

/** 新建一个默认值的子规则草稿。 */
export function newSubDraft(): SubDraft {
  return toSubDraft({ ...defaultSubRuleSpec });
}

/**
 * 把规则转换为表单草稿；新增时使用默认值。
 * 只取可编辑字段，去掉 id、运行状态与统计，避免它们被原样提交。
 */
export function toRuleDraft(rule?: RuleView): RuleDraft {
  const source: RuleSpec = rule ? pickSpec(rule) : { ...defaultRuleSpec, rate_limit: { ...defaultRuleSpec.rate_limit } };
  const { ip_filter_list, auth_lines, sub_rules, default_rule, ...rest } = source;
  return {
    ...rest,
    ip_filter_text: ip_filter_list.join('\n'),
    auth_text: auth_lines.join('\n'),
    sub_rules: sub_rules.map(toSubDraft),
    default_rule: toSubDraft(default_rule),
  };
}

/** 从规则视图中取出可编辑的字段。 */
function pickSpec(rule: RuleView): RuleSpec {
  const {
    id: _id,
    status: _status,
    error: _error,
    stats: _stats,
    ...spec
  } = rule;
  return spec;
}

/**
 * 把多行文本拆成数组：去掉首尾空白与空行，并去重（保持首次出现的顺序）。
 * 用于 IP 列表、认证信息、前端地址与后端地址。
 */
export function splitLines(text: string): string[] {
  const items = text
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
  return Array.from(new Set(items));
}

/** 把子规则草稿转换为接口结构。 */
export function fromSubDraft(draft: SubDraft): SubRuleSpec {
  const { uid: _uid, frontend_text, backend_text, ...rest } = draft;
  return {
    ...rest,
    name: rest.name.trim(),
    group: rest.group.trim(),
    frontend_addrs: splitLines(frontend_text),
    backend_addrs: splitLines(backend_text),
  };
}

/** 把规则草稿转换为新增与修改接口的请求体。 */
export function fromRuleDraft(draft: RuleDraft): RuleSpec {
  const { ip_filter_text, auth_text, sub_rules, default_rule, ...rest } = draft;
  return {
    ...rest,
    name: rest.name.trim(),
    ip_filter_list: splitLines(ip_filter_text),
    auth_lines: splitLines(auth_text),
    sub_rules: sub_rules.map(fromSubDraft),
    default_rule: fromSubDraft(default_rule),
  };
}

/** 域名（允许 *. 通配前缀），例如 nas.example.com、*.example.com。 */
const DOMAIN_PATTERN = /^(\*\.)?([A-Za-z0-9_-]+\.)*[A-Za-z0-9_-]+$/;

/**
 * 校验后端地址：必须是 http:// 或 https:// 开头的合法 URL。
 * 仅做前端的基本检查，最终以服务端校验为准。
 */
export function isValidBackend(value: string): boolean {
  if (!/^https?:\/\//i.test(value)) {
    return false;
  }
  try {
    new URL(value);
    return true;
  } catch {
    return false;
  }
}

/**
 * 校验一条子规则草稿，返回第一条错误文案；合法时返回 null。
 * 启用的子规则必须填写前端地址与后端地址；停用或默认规则只校验已填写的内容格式。
 * @param sub 子规则草稿
 * @param isDefault 是否为默认规则（默认规则不需要前端地址）
 */
export function validateSubDraft(sub: SubDraft, isDefault: boolean): string | null {
  const frontends = splitLines(sub.frontend_text);
  const backends = splitLines(sub.backend_text);
  if (!isDefault) {
    if (sub.enabled && frontends.length === 0) {
      return t('请输入前端地址');
    }
    if (frontends.some((domain) => !DOMAIN_PATTERN.test(domain))) {
      return t('前端地址格式不正确');
    }
  }
  if (sub.enabled && !isDefault && backends.length === 0) {
    return t('请输入后端地址');
  }
  if (backends.some((backend) => !isValidBackend(backend))) {
    return t('后端地址需以 http:// 或 https:// 开头');
  }
  return null;
}

/**
 * 校验整个规则草稿，返回第一条错误文案；合法时返回 null。
 * 校验的是前端即可判断的问题，其余交给服务端返回的错误信息展示。
 */
export function validateRuleDraft(draft: RuleDraft): string | null {
  if (!draft.listen_ipv4 && !draft.listen_ipv6) {
    return t('至少选择一种监听类型');
  }
  if (!Number.isInteger(draft.listen_port) || draft.listen_port < 1 || draft.listen_port > 65535) {
    return t('监听端口需为 1–65535 的整数');
  }
  if (!Number.isInteger(draft.max_header_kb) || draft.max_header_kb < 32 || draft.max_header_kb > 10240) {
    return t('最大请求头大小需在 32–10240 之间');
  }
  const authLines = splitLines(draft.auth_text);
  if (authLines.some((line) => !line.includes(':') || line.startsWith(':'))) {
    return t('认证信息格式为 用户名:密码，每行一条');
  }
  const subs: { sub: SubDraft; isDefault: boolean }[] = [
    ...draft.sub_rules.map((sub) => ({ sub, isDefault: false })),
    { sub: draft.default_rule, isDefault: true },
  ];
  for (const { sub, isDefault } of subs) {
    const error = validateSubDraft(sub, isDefault);
    if (error) {
      return error;
    }
  }
  // 基本认证依赖规则的全局认证账号，没有账号时开启会导致所有请求都无法通过。
  const needAuth = subs.some(({ sub }) => sub.basic_auth);
  if (needAuth && authLines.length === 0) {
    return t('开启基本认证需要先在规则全局认证设置中填写账号');
  }
  return null;
}
