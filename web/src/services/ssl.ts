import { del, get, instance, post } from 'utils/request';

/**
 * SSL 证书接口的类型与调用封装，与服务端 `server/src/ssl` 的 JSON 结构保持一致。
 * 接口字段在服务端为 snake_case，这里在 service 层统一转换为 camelCase；页面只使用本文件导出的类型。
 * 私钥、Token、EAB HMAC 永远不会由服务端返回，因此这里的类型中也不包含这些字段。
 */

/** 证书的添加方式：ACME 自动申请、上传文件、粘贴 PEM 文本。 */
export type SslSource = 'upload' | 'paste' | 'acme';

/** 证书状态：已就绪、申请中（ACME 异步签发，需要轮询）、失败。 */
export type SslStatus = 'ready' | 'issuing' | 'failed';

/** ACME 证书颁发机构。`self_signed` 仅用于测试，浏览器不会信任；`letsencrypt_staging` 证书同样不受信任。 */
export type AcmeCa = 'letsencrypt' | 'letsencrypt_staging' | 'zerossl' | 'self_signed' | 'custom';

/** 证书私钥算法。 */
export type KeyAlgorithm = 'RSA2048' | 'RSA3072' | 'RSA4096' | 'EC256' | 'EC384';

/** ACME 证书的申请参数（仅 source 为 acme 时存在）。 */
export interface AcmeInfo {
  /** 颁发机构。 */
  ca: AcmeCa;
  /** ACME 目录 URL，仅 custom 时有值，其它情况为空字符串。 */
  caUrl: string;
  /** 注册 ACME 账号使用的邮箱，空字符串表示使用服务端预设。 */
  email: string;
  /** 私钥算法。 */
  keyAlgorithm: string;
  /** 是否自动续期。 */
  autoRenew: boolean;
  /** 是否启用 EAB 认证。 */
  eab: boolean;
}

/** 单张证书。 */
export interface SslCert {
  /** 证书 id，由服务端生成。 */
  id: string;
  /** 备注，留空时服务端以第一个域名作为备注。 */
  remark: string;
  /** 添加方式。 */
  source: SslSource;
  /** 证书状态。 */
  status: SslStatus;
  /** 证书覆盖的域名或 IP 列表。 */
  domains: string[];
  /** 生效时间（unix 秒），0 表示未知。 */
  notBefore: number;
  /** 到期时间（unix 秒），0 表示未知。 */
  notAfter: number;
  /** 失败原因，空字符串表示无。 */
  error: string;
  /** ACME 申请信息，非 ACME 证书为 null。 */
  acme: AcmeInfo | null;
  /** 创建时间（unix 秒）。 */
  createdAt: number;
  /** 最近更新时间（unix 秒）。 */
  updatedAt: number;
}

/** 证书列表接口的返回值。 */
export interface SslCertList {
  /** 证书列表。 */
  certs: SslCert[];
  /** 加载时发现的问题（如无法解析的证书文件），非空时页面顶部提示。 */
  warnings: string[];
}

/** 导入证书（文件或粘贴）的请求参数。证书与私钥均为 PEM 文本，由浏览器读取后提交。 */
export interface ImportCertSpec {
  /** 备注，可留空。 */
  remark: string;
  /** 添加方式，只能是 upload 或 paste。 */
  source: 'upload' | 'paste';
  /** 证书 PEM 文本。 */
  certPem: string;
  /** 私钥 PEM 文本。 */
  keyPem: string;
}

/** EAB（External Account Binding）凭据。 */
export interface EabSpec {
  /** EAB Key ID。 */
  kid: string;
  /** EAB HMAC Key。 */
  hmacKey: string;
}

/** ACME 申请证书的请求参数。 */
export interface AcmeCertSpec {
  /** 备注，可留空。 */
  remark: string;
  /** 颁发机构。 */
  ca: AcmeCa;
  /** ACME 目录 URL，仅 custom 时传递，其它情况不发送该字段。 */
  caUrl?: string;
  /** EAB 凭据，未开启时为 null。 */
  eab: EabSpec | null;
  /** 域名或 IP 列表，已去空白去重。 */
  domains: string[];
  /** 邮箱，留空表示使用 ACME 预设客户端邮箱。 */
  email: string;
  /** 私钥算法。 */
  keyAlgorithm: KeyAlgorithm;
  /** Cloudflare API 令牌，自签证书时为空字符串。 */
  cfToken: string;
  /** 是否自动续期。 */
  autoRenew: boolean;
}

/** 服务端返回的证书原始结构（snake_case）。 */
interface RawAcmeInfo {
  ca: AcmeCa;
  ca_url: string;
  email: string;
  key_algorithm: string;
  auto_renew: boolean;
  eab: boolean;
}

/** 服务端返回的证书原始结构（snake_case）。 */
interface RawCert {
  id: string;
  remark: string;
  source: SslSource;
  status: SslStatus;
  domains: string[];
  not_before: number;
  not_after: number;
  error: string;
  acme: RawAcmeInfo | null;
  created_at: number;
  updated_at: number;
}

const BASE = '/api/ssl';

/** 把服务端的 ACME 信息转换为前端结构。 */
const toAcmeInfo = (raw: RawAcmeInfo | null): AcmeInfo | null =>
  raw
    ? {
        ca: raw.ca,
        caUrl: raw.ca_url ?? '',
        email: raw.email ?? '',
        keyAlgorithm: raw.key_algorithm ?? '',
        autoRenew: Boolean(raw.auto_renew),
        eab: Boolean(raw.eab),
      }
    : null;

/** 把服务端的证书转换为前端结构；域名与错误信息做防御性兜底。 */
const toCert = (raw: RawCert): SslCert => ({
  id: raw.id,
  remark: raw.remark ?? '',
  source: raw.source,
  status: raw.status,
  domains: Array.isArray(raw.domains) ? raw.domains : [],
  notBefore: raw.not_before ?? 0,
  notAfter: raw.not_after ?? 0,
  error: raw.error ?? '',
  acme: toAcmeInfo(raw.acme),
  createdAt: raw.created_at ?? 0,
  updatedAt: raw.updated_at ?? 0,
});

/** 读取全部证书与加载告警。 */
export async function listCerts(): Promise<SslCertList> {
  const res = await get<{ ret: number; certs: RawCert[]; warnings: string[] }>(`${BASE}/certs`);
  return {
    certs: (res.certs ?? []).map(toCert),
    warnings: res.warnings ?? [],
  };
}

/** 通过文件或粘贴方式导入证书，返回新证书。 */
export async function importCert(spec: ImportCertSpec): Promise<SslCert> {
  const res = await post<{ ret: number; cert: RawCert }>(`${BASE}/certs/import`, {
    remark: spec.remark,
    source: spec.source,
    cert_pem: spec.certPem,
    key_pem: spec.keyPem,
  });
  return toCert(res.cert);
}

/** 通过 ACME 申请证书。ACME 证书返回时状态为 issuing，自签证书直接为 ready。 */
export async function createAcmeCert(spec: AcmeCertSpec): Promise<SslCert> {
  const res = await post<{ ret: number; cert: RawCert }>(`${BASE}/certs/acme`, {
    remark: spec.remark,
    ca: spec.ca,
    // 仅自定义 CA 需要目录地址，其它情况不发送，避免服务端误用
    ca_url: spec.ca === 'custom' ? spec.caUrl : undefined,
    eab: spec.eab ? { kid: spec.eab.kid, hmac_key: spec.eab.hmacKey } : null,
    domains: spec.domains,
    email: spec.email,
    key_algorithm: spec.keyAlgorithm,
    cf_token: spec.cfToken,
    auto_renew: spec.autoRenew,
  });
  return toCert(res.cert);
}

/** 重新申请 ACME 证书，返回更新后的证书。 */
export async function renewCert(id: string): Promise<SslCert> {
  const res = await post<{ ret: number; cert: RawCert }>(`${BASE}/certs/${encodeURIComponent(id)}/renew`);
  return toCert(res.cert);
}

/** 删除证书。 */
export function deleteCert(id: string): Promise<{ ret: number }> {
  return del<{ ret: number }>(`${BASE}/certs/${encodeURIComponent(id)}`);
}

/**
 * 导出证书包（ZIP，含证书、证书链与私钥），返回 Blob，由页面触发下载。
 *
 * ZIP 内含私钥，接口需要登录。以 blob 返回时，错误响应（如证书仍在申请中的 400）的 JSON 信息
 * 由 request 拦截器读出后抛出，因此这里不需要单独处理。
 */
export async function exportCert(id: string): Promise<Blob> {
  return (await instance.get(`${BASE}/certs/${encodeURIComponent(id)}/export`, {
    responseType: 'blob',
  })) as unknown as Blob;
}

/**
 * 导出文件名，规则与服务端 `server/src/ssl/export.rs` 的 `archive_file_name` 保持一致：
 * 优先备注，其次第一个域名，都没有时用 `certificate`；只保留字母、数字、`-`、`_`、`.`，
 * 首尾的 `.`、`_` 去掉，最多 64 个字符。
 * 浏览器通过 `a.download` 决定保存名，因此这里自行生成，不依赖响应头。
 */
export const exportFileName = (cert: SslCert): string => {
  const clean = (raw: string): string =>
    Array.from(raw.trim())
      .slice(0, 64)
      .join('')
      .replace(/[^\p{L}\p{N}\-_.]/gu, '_')
      .replace(/^[._]+|[._]+$/g, '');
  const stem = [cert.remark, cert.domains[0] ?? ''].map(clean).find((name) => name) ?? 'certificate';
  return `${stem}.zip`;
};
