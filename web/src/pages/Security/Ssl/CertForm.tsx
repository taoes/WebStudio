import React, { useRef, useState } from 'react';
import { Button, Drawer, Input, MessagePlugin, Select, Switch, Textarea } from 'tdesign-react';
import { AcmeCa, createAcmeCert, importCert, KeyAlgorithm, SslSource } from 'services/ssl';
import { useI18n } from 'i18n';
import Field from '../Field';
import { UploadIcon } from 'tdesign-icons-react';

/** 添加方式的取值：与接口 source 字段一致，acme 表示 ACME 自动申请。 */
type FormSource = SslSource;

/** 证书颁发机构选项。`label` 为中文原文，展示时经 t() 翻译。 */
const CA_OPTIONS: { label: string; value: AcmeCa }[] = [
  { label: "Let's Encrypt", value: 'letsencrypt' },
  { label: 'ZeroSSL', value: 'zerossl' },
  { label: "Let's Encrypt（测试环境，证书不受信任）", value: 'letsencrypt_staging' },
  { label: '自签证书（仅测试，不会被浏览器信任）', value: 'self_signed' },
  { label: '自定义', value: 'custom' },
];

/** 私钥算法选项。 */
const KEY_ALGORITHM_OPTIONS: { label: string; value: KeyAlgorithm }[] = [
  { label: 'RSA2048', value: 'RSA2048' },
  { label: 'RSA3072', value: 'RSA3072' },
  { label: 'RSA4096', value: 'RSA4096' },
  { label: 'EC256（ECDSA P-256）', value: 'EC256' },
  { label: 'EC384（ECDSA P-384）', value: 'EC384' },
];

/** 添加方式选项。 */
const SOURCE_OPTIONS: { label: string; value: FormSource }[] = [
  { label: 'ACME', value: 'acme' },
  { label: '文件', value: 'upload' },
  { label: '粘贴', value: 'paste' },
];

/** 证书与私钥文件允许选择的扩展名。 */
const CERT_FILE_ACCEPT = '.pem,.crt,.cer,.key';

/** 表单全部状态，新增时使用默认值。 */
interface FormState {
  /** 备注，可留空；留空时服务端以第一个域名作为备注。 */
  remark: string;
  /** 添加方式。 */
  source: FormSource;
  /** 文件方式读取到的证书 PEM 文本。 */
  certPem: string;
  /** 文件方式已选证书文件名，仅用于展示。 */
  certFileName: string;
  /** 文件方式读取到的私钥 PEM 文本。 */
  keyPem: string;
  /** 文件方式已选私钥文件名，仅用于展示。 */
  keyFileName: string;
  /** 粘贴方式的证书 PEM 文本；与文件方式分开保存，切换添加方式时各自保留输入。 */
  pasteCert: string;
  /** 粘贴方式的私钥 PEM 文本。 */
  pasteKey: string;
  /** ACME 颁发机构。 */
  ca: AcmeCa;
  /** 自定义 ACME 目录 URL，仅 custom 时使用。 */
  caUrl: string;
  /** 是否启用 EAB 认证。 */
  eabEnabled: boolean;
  /** EAB Key ID。 */
  eabKid: string;
  /** EAB HMAC Key，只在本地表单中存在，提交后不会再由服务端返回。 */
  eabHmacKey: string;
  /** 域名或 IP 列表原文，每行一条，提交前拆分去重。 */
  domainsText: string;
  /** 邮箱，留空使用 ACME 预设客户端邮箱。 */
  email: string;
  /** 私钥算法。 */
  keyAlgorithm: KeyAlgorithm;
  /** Cloudflare API 令牌，自签证书时隐藏且不提交。 */
  cfToken: string;
  /** 是否自动续期。 */
  autoRenew: boolean;
}

/** 新增弹窗的默认值：ACME 方式，Let's Encrypt，RSA2048，自动续期开启。 */
const initialState: FormState = {
  remark: '',
  source: 'acme',
  certPem: '',
  certFileName: '',
  keyPem: '',
  keyFileName: '',
  pasteCert: '',
  pasteKey: '',
  ca: 'letsencrypt',
  caUrl: '',
  eabEnabled: false,
  eabKid: '',
  eabHmacKey: '',
  domainsText: '',
  email: '',
  keyAlgorithm: 'RSA2048',
  cfToken: '',
  autoRenew: true,
};

/**
 * 按行拆分域名或 IP 列表：去掉首尾空白，忽略空行，并按出现顺序去重。
 * 同时兼容 Windows 换行符。
 */
export const parseDomains = (text: string): string[] => {
  const lines = text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
  return Array.from(new Set(lines));
};

/** 判断字符串是否为 http 或 https 的合法 URL。 */
const isHttpUrl = (value: string): boolean => {
  try {
    const url = new URL(value);
    return url.protocol === 'http:' || url.protocol === 'https:';
  } catch {
    return false;
  }
};

/** 以文本方式读取本地文件。使用 FileReader 以兼容目标浏览器范围内的旧版本。 */
const readFileText = (file: File): Promise<string> =>
  new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result ?? ''));
    reader.onerror = () => reject(reader.error ?? new Error('read failed'));
    reader.readAsText(file);
  });

interface CertFormProps {
  /** 是否显示弹窗。 */
  visible: boolean;
  /** 关闭弹窗（取消或添加成功后调用）。 */
  onClose: () => void;
  /** 添加成功后回调，父组件据此刷新列表。 */
  onSaved: () => void;
}

/**
 * 添加证书弹窗。三种添加方式共用公共字段，其余字段随方式切换：
 * - 文件：在浏览器内读取证书与私钥文件的文本，以 PEM 提交，不使用 multipart 上传；
 * - 粘贴：直接粘贴证书与私钥的 PEM 文本；
 * - ACME：选择颁发机构并通过 Cloudflare DNS-01 验证自动申请。
 * 弹窗由父组件通过 key 重新挂载，因此每次打开都是默认值。
 * 前端只做必填与格式的基础校验，最终以服务端校验结果为准。
 */
export default function CertForm({ visible, onClose, onSaved }: CertFormProps) {
  const { t } = useI18n();
  const [state, setState] = useState<FormState>(initialState);
  const [submitting, setSubmitting] = useState(false);
  const certInputRef = useRef<HTMLInputElement>(null);
  const keyInputRef = useRef<HTMLInputElement>(null);

  /** 局部更新表单字段。 */
  const patch = (changes: Partial<FormState>) => setState((prev) => ({ ...prev, ...changes }));

  /**
   * 切换颁发机构。ZeroSSL 必须使用 EAB 凭据，因此选择它时默认开启 EAB；
   * 之后用户仍可手动关闭。
   */
  const handleCaChange = (value: AcmeCa) => {
    patch(value === 'zerossl' ? { ca: value, eabEnabled: true } : { ca: value });
  };

  /** 在文件与粘贴两种方式之间切换时，保留各自已输入的内容。 */
  const handleSourceChange = (value: FormSource) => {
    patch({ source: value });
  };

  /** 读取用户选择的证书或私钥文件，展示文件名并保存文本内容。 */
  const handleFileChange = async (event: React.ChangeEvent<HTMLInputElement>, kind: 'cert' | 'key') => {
    const file = event.target.files?.[0];
    // 清空 input 的值，使用户再次选择同一个文件时仍能触发 change
    event.target.value = '';
    if (!file) {
      return;
    }
    try {
      const text = await readFileText(file);
      if (kind === 'cert') {
        patch({ certPem: text, certFileName: file.name });
      } else {
        patch({ keyPem: text, keyFileName: file.name });
      }
    } catch {
      MessagePlugin.error(t('读取文件失败，请重新选择'));
    }
  };

  /** 返回当前表单的第一条校验错误，全部通过时返回 null。 */
  const validate = (domains: string[]): string | null => {
    if (state.source === 'upload') {
      return state.certPem.trim() && state.keyPem.trim() ? null : t('请选择要上传的证书文件与 Key 文件');
    }
    if (state.source === 'paste') {
      return state.pasteCert.trim() && state.pasteKey.trim() ? null : t('请填写证书（PEM）与私钥（PEM）');
    }
    if (domains.length === 0) {
      return t('请至少填写一个域名或 IP');
    }
    if (state.ca === 'custom' && !isHttpUrl(state.caUrl.trim())) {
      return t('请填写正确的 ACME 目录 URL，以 http:// 或 https:// 开头');
    }
    if (state.eabEnabled && (!state.eabKid.trim() || !state.eabHmacKey.trim())) {
      return t('开启 EAB 认证时需填写 EAB Key ID 与 EAB HMAC Key');
    }
    if (state.ca !== 'self_signed' && !state.cfToken.trim()) {
      return t('请填写 Cloudflare Token');
    }
    return null;
  };

  /** 校验通过后提交：文件与粘贴走导入接口，ACME 走申请接口。 */
  const handleSubmit = async () => {
    const remark = state.remark.trim();
    const domains = parseDomains(state.domainsText);
    const error = validate(domains);
    if (error) {
      MessagePlugin.warning(error);
      return;
    }
    setSubmitting(true);
    try {
      if (state.source === 'acme') {
        const cert = await createAcmeCert({
          remark,
          ca: state.ca,
          caUrl: state.caUrl.trim(),
          eab: state.eabEnabled ? { kid: state.eabKid.trim(), hmacKey: state.eabHmacKey.trim() } : null,
          domains,
          email: state.email.trim(),
          keyAlgorithm: state.keyAlgorithm,
          cfToken: state.ca === 'self_signed' ? '' : state.cfToken.trim(),
          autoRenew: state.autoRenew,
        });
        // 自签证书直接就绪，其余 ACME 证书需要异步签发
        MessagePlugin.success(cert.status === 'issuing' ? t('已开始申请，请稍候') : t('证书已添加'));
      } else {
        const isUpload = state.source === 'upload';
        await importCert({
          remark,
          source: state.source,
          certPem: (isUpload ? state.certPem : state.pasteCert).trim(),
          keyPem: (isUpload ? state.keyPem : state.pasteKey).trim(),
        });
        MessagePlugin.success(t('证书已添加'));
      }
      onSaved();
      onClose();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('添加失败'));
    } finally {
      setSubmitting(false);
    }
  };

  const isAcme = state.source === 'acme';
  const isSelfSigned = state.ca === 'self_signed';

  return (
    <Drawer
      header={t('添加证书')}
      visible={visible}
      size='33%'
      closeOnOverlayClick={false}
      confirmBtn={{ content: t('添加'), loading: submitting }}
      cancelBtn={t('取消')}
      onConfirm={handleSubmit}
      onClose={onClose}
      onCancel={onClose}
      destroyOnClose
    >
      <div style={{ paddingRight: 8 }}>
        <Field label={t('证书备注')} hint={t('可选，留空时使用第一个域名作为备注')}>
          <Input value={state.remark} maxlength={64} onChange={(value) => patch({ remark: String(value) })} />
        </Field>
        <Field label={t('添加方式')}>
          <Select
            style={{ width: 360 }}
            value={state.source}
            options={SOURCE_OPTIONS.map((item) => ({ label: t(item.label), value: item.value }))}
            onChange={(value) => handleSourceChange(value as FormSource)}
          />
        </Field>

        {state.source === 'upload' && (
          <>
            <input
              ref={certInputRef}
              type='file'
              accept={CERT_FILE_ACCEPT}
              hidden
              onChange={(event) => handleFileChange(event, 'cert')}
            />
            <input
              ref={keyInputRef}
              type='file'
              accept={CERT_FILE_ACCEPT}
              hidden
              onChange={(event) => handleFileChange(event, 'key')}
            />
            <Field label={t('证书')} hint={state.certFileName || undefined}>
              <Button icon={<UploadIcon />} variant='outline' onClick={() => certInputRef.current?.click()}>
                {t('选择要上传的证书文件')}
              </Button>
            </Field>
            <Field label='Key' hint={state.keyFileName || undefined}>
              <Button icon={<UploadIcon />} variant='outline' onClick={() => keyInputRef.current?.click()}>
                {t('选择要上传的Key文件')}
              </Button>
            </Field>
          </>
        )}

        {state.source === 'paste' && (
          <>
            <Field label={t('证书（PEM）')}>
              <Textarea
                value={state.pasteCert}
                autosize={{ minRows: 4, maxRows: 8 }}
                placeholder={'-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----'}
                onChange={(value) => patch({ pasteCert: String(value) })}
              />
            </Field>
            <Field label={t('私钥（PEM）')}>
              <Textarea
                value={state.pasteKey}
                autosize={{ minRows: 4, maxRows: 8 }}
                placeholder={'-----BEGIN PRIVATE KEY-----\n...\n-----END PRIVATE KEY-----'}
                onChange={(value) => patch({ pasteKey: String(value) })}
              />
            </Field>
          </>
        )}

        {isAcme && (
          <>
            <Field label={t('证书颁发机构')}>
              <Select
                style={{ width: 360 }}
                value={state.ca}
                options={CA_OPTIONS.map((item) => ({ label: t(item.label), value: item.value }))}
                onChange={(value) => handleCaChange(value as AcmeCa)}
              />
            </Field>
            {state.ca === 'custom' && (
              <Field label={t('ACME 目录 URL')} hint={t('例如 https://acme.example.com/directory')}>
                <Input
                  value={state.caUrl}
                  placeholder='https://'
                  onChange={(value) => patch({ caUrl: String(value) })}
                />
              </Field>
            )}
            <Field
              label={t('EAB 认证')}
              hint={
                state.ca === 'zerossl' ? t('ZeroSSL 需要 EAB 凭据，请开启并填写下方的 Key ID 与 HMAC Key') : undefined
              }
            >
              <Switch value={state.eabEnabled} onChange={(value) => patch({ eabEnabled: Boolean(value) })} />
            </Field>
            {state.eabEnabled && (
              <>
                <Field label='EAB Key ID'>
                  <Input value={state.eabKid} onChange={(value) => patch({ eabKid: String(value) })} />
                </Field>
                <Field label='EAB HMAC Key'>
                  <Input
                    type='password'
                    autocomplete='off'
                    value={state.eabHmacKey}
                    onChange={(value) => patch({ eabHmacKey: String(value) })}
                  />
                </Field>
              </>
            )}
            <Field label={t('验证方式')}>
              <Input style={{ width: 240 }} value='Cloudflare' disabled />
            </Field>
            <Field label=''>
              <div style={{ color: 'var(--td-brand-color)', lineHeight: '22px' }}>
                {t('创建令牌 -> 编辑区域 DNS（使用模板）')}
              </div>
              <div style={{ color: 'var(--td-error-color)', lineHeight: '22px' }}>
                {t('注意！全局 token 是无法使用的')}
              </div>
            </Field>
            {!isSelfSigned && (
              <Field label='Token'>
                <Input
                  type='password'
                  autocomplete='off'
                  value={state.cfToken}
                  onChange={(value) => patch({ cfToken: String(value) })}
                />
              </Field>
            )}
            <Field label={t('域名/IP列表')} hint={t('自签证书允许填写 IP')}>
              <Textarea
                value={state.domainsText}
                autosize={{ minRows: 3, maxRows: 6 }}
                placeholder={t('一行一条域名，支持通配符域名，例如 *.abc.com')}
                onChange={(value) => patch({ domainsText: String(value) })}
              />
            </Field>
            <Field label={t('电子邮箱')}>
              <Input
                value={state.email}
                placeholder={t('留空表示使用 ACME 预设客户端邮箱')}
                onChange={(value) => patch({ email: String(value) })}
              />
            </Field>
            <Field label={t('算法选择')}>
              <Select
                style={{ width: 240 }}
                value={state.keyAlgorithm}
                options={KEY_ALGORITHM_OPTIONS.map((item) => ({ label: item.label, value: item.value }))}
                onChange={(value) => patch({ keyAlgorithm: value as KeyAlgorithm })}
              />
            </Field>
            <Field label={t('自动续期')}>
              <Switch value={state.autoRenew} onChange={(value) => patch({ autoRenew: Boolean(value) })} />
            </Field>
          </>
        )}
      </div>
    </Drawer>
  );
}
