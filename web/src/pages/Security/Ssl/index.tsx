import React, { memo, useCallback, useEffect, useRef, useState } from 'react';
import { Alert, Button, Card, DialogPlugin, MessagePlugin, Space, Table, Tag, Tooltip } from 'tdesign-react';
import {
  AcmeCa,
  deleteCert,
  exportCert,
  exportFileName,
  listCerts,
  renewCert,
  SslCert,
  SslSource,
  SslStatus,
} from 'services/ssl';
import { useI18n } from 'i18n';
import CertForm from './CertForm';
import { AddIcon, RefreshIcon } from 'tdesign-icons-react';

/** 存在申请中的证书时的轮询间隔（毫秒）。 */
const POLL_INTERVAL = 3000;
/** 即将过期的阈值（秒）：到期前 30 天内提示。 */
const EXPIRING_SECONDS = 30 * 24 * 60 * 60;

/** 把 unix 秒格式化为本地时间的 YYYY-MM-DD；0 表示未知，显示为 "-"。 */
export const formatDate = (unixSeconds: number): string => {
  if (!unixSeconds) {
    return '-';
  }
  const date = new Date(unixSeconds * 1000);
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
};

/** 距离到期的剩余秒数；到期时间未知时返回无穷大，视为不会过期。 */
const secondsUntilExpiry = (cert: SslCert): number =>
  cert.notAfter > 0 ? cert.notAfter - Date.now() / 1000 : Number.POSITIVE_INFINITY;

/** 证书是否在到期前 30 天内（包括已过期）。 */
const isExpiringSoon = (cert: SslCert): boolean => secondsUntilExpiry(cert) <= EXPIRING_SECONDS;

/** ACME 颁发机构的中文原文，展示时经 t() 翻译。 */
const CA_LABELS: Record<AcmeCa, string> = {
  letsencrypt: "Let's Encrypt",
  letsencrypt_staging: "Let's Encrypt（测试环境）",
  zerossl: 'ZeroSSL',
  self_signed: '自签证书（仅测试）',
  custom: '自定义',
};

/** 添加方式的中文原文。 */
const SOURCE_LABELS: Record<SslSource, string> = {
  acme: 'ACME',
  upload: '文件',
  paste: '粘贴',
};

/** 证书状态的中文原文与标签主题。 */
const STATUS_META: Record<SslStatus, { label: string; theme: 'success' | 'warning' | 'danger' }> = {
  ready: { label: '已就绪', theme: 'success' },
  issuing: { label: '申请中', theme: 'warning' },
  failed: { label: '失败', theme: 'danger' },
};

/**
 * SSL 证书列表页：展示全部证书，并提供添加、重新申请（仅 ACME）与删除。
 * 存在申请中的证书时每 3 秒静默刷新，全部结束后停止轮询；卸载时清理定时器。
 */
export default memo(() => {
  const { t } = useI18n();
  const [certs, setCerts] = useState<SslCert[]>([]);
  const [warnings, setWarnings] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);
  const [formVisible, setFormVisible] = useState(false);
  const [formKey, setFormKey] = useState(0);
  // 防止轮询在上一次请求未返回时重复发起请求
  const inFlightRef = useRef(false);

  /**
   * 读取证书列表。silent 为 true 时用于后台轮询：不显示加载状态，失败也不弹出提示，等待下一次轮询重试。
   */
  const load = useCallback(
    async (silent = false) => {
      if (silent && inFlightRef.current) {
        return;
      }
      inFlightRef.current = true;
      if (!silent) {
        setLoading(true);
      }
      try {
        const result = await listCerts();
        setCerts(result.certs);
        setWarnings(result.warnings);
      } catch (err) {
        if (!silent) {
          MessagePlugin.error(err instanceof Error ? err.message : t('读取证书列表失败'));
        }
      } finally {
        inFlightRef.current = false;
        if (!silent) {
          setLoading(false);
        }
      }
    },
    [t],
  );

  useEffect(() => {
    load();
  }, [load]);

  // 只要有证书处于申请中就开启轮询；依赖项为布尔值，全部结束后effect 清理会停止定时器。
  const hasIssuing = certs.some((cert) => cert.status === 'issuing');
  useEffect(() => {
    if (!hasIssuing) {
      return undefined;
    }
    const timer = window.setInterval(() => load(true), POLL_INTERVAL);
    return () => window.clearInterval(timer);
  }, [hasIssuing, load]);

  const openCreate = () => {
    setFormKey((key) => key + 1);
    setFormVisible(true);
  };

  /** 重新申请 ACME 证书。 */
  const handleRenew = async (cert: SslCert) => {
    try {
      await renewCert(cert.id);
      MessagePlugin.success(t('已开始重新申请，请稍候'));
      await load();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('重新申请失败'));
    }
  };

  /**
   * 导出证书包并触发浏览器下载。
   * 失败时提示接口返回的原因（如仍在申请中）；object URL 延迟释放，避免部分浏览器下载失败。
   */
  const handleExport = async (cert: SslCert) => {
    try {
      const blob = await exportCert(cert.id);
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = exportFileName(cert);
      document.body.appendChild(link);
      link.click();
      link.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 0);
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('导出失败'));
    }
  };

  /** 删除证书前弹出确认框，确认后删除并刷新列表。 */
  const confirmDelete = (cert: SslCert) => {
    const name = cert.remark || cert.domains[0] || cert.id;
    DialogPlugin.confirm({
      header: t('删除证书'),
      body: t('确认删除证书「{name}」？删除后不可恢复，使用该证书的服务将无法继续使用它。', { name }),
      confirmBtn: { content: t('删除'), theme: 'danger' },
      cancelBtn: t('取消'),
      onConfirm: async () => {
        try {
          await deleteCert(cert.id);
          MessagePlugin.success(t('证书已删除'));
          await load();
        } catch (err) {
          MessagePlugin.error(err instanceof Error ? err.message : t('删除失败'));
        }
      },
    });
  };

  /** 有效期旁的过期提示：已过期显示红色标签，到期前 30 天内显示黄色标签；到期时间未知时不显示。 */
  const renderExpiry = (cert: SslCert) => {
    if (!cert.notAfter) {
      return null;
    }
    if (secondsUntilExpiry(cert) <= 0) {
      return (
        <Tag theme='danger' variant='light'>
          {t('已过期')}
        </Tag>
      );
    }
    if (isExpiringSoon(cert)) {
      return (
        <Tag theme='warning' variant='light'>
          {t('即将过期')}
        </Tag>
      );
    }
    return null;
  };

  const renderSource = (cert: SslCert) => (
    <Space direction='vertical' size={2}>
      <Tag variant='light'>{t(SOURCE_LABELS[cert.source])}</Tag>
      {cert.source === 'acme' && cert.acme && (
        <span style={{ fontSize: 12, color: 'var(--td-text-color-secondary)' }}>{t(CA_LABELS[cert.acme.ca])}</span>
      )}
    </Space>
  );

  const renderStatus = (cert: SslCert) => {
    const meta = STATUS_META[cert.status];
    return (
      <Space direction='vertical' size={2}>
        <Tag theme={meta.theme} variant='light'>
          {t(meta.label)}
        </Tag>
        {cert.status === 'failed' && cert.error && (
          <Tooltip content={cert.error}>
            <span
              style={{
                fontSize: 12,
                color: 'var(--td-error-color)',
                maxWidth: 200,
                display: 'inline-block',
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                whiteSpace: 'nowrap',
              }}
            >
              {cert.error}
            </span>
          </Tooltip>
        )}
      </Space>
    );
  };

  return (
    <>
      {warnings.length > 0 && (
        <Alert
          theme='warning'
          style={{ marginBottom: 12 }}
          message={
            <>
              <div>{t('证书目录中存在 {n} 处问题（已跳过），请检查对应文件：', { n: warnings.length })}</div>
              {warnings.map((warning) => (
                <div key={warning}>{warning}</div>
              ))}
            </>
          }
        />
      )}
      <Card
        bordered
        title={t('SSL证书')}
        actions={
          <Space>
            <Button icon={<RefreshIcon />} variant='outline' onClick={() => load()}>
              {t('刷新')}
            </Button>
            <Button icon={<AddIcon />} theme='primary' onClick={openCreate}>
              {t('添加证书')}
            </Button>
          </Space>
        }
      >
        <div style={{ marginBottom: 12, fontSize: 12, color: 'var(--td-text-color-placeholder)' }}>
          {t('证书用于为 WebStudio 启用 HTTPS。ACME 证书通过 Cloudflare DNS-01 验证自动申请，并可按设置自动续期。')}
        </div>
        <Table
          rowKey='id'
          size='small'
          loading={loading}
          data={certs}
          empty={t('暂无证书，点击「添加证书」开始配置')}
          columns={[
            {
              colKey: 'remark',
              title: t('备注'),
              width: 160,
              ellipsis: true,
              cell: ({ row }) => row.remark || '-',
            },
            {
              colKey: 'source',
              title: t('添加方式'),
              width: 140,
              cell: ({ row }) => renderSource(row),
            },
            {
              colKey: 'domains',
              title: t('域名'),
              ellipsis: true,
              cell: ({ row }) =>
                row.domains.length > 0 ? (
                  <div style={{ whiteSpace: 'pre-line', lineHeight: '20px' }}>{row.domains.join('\n')}</div>
                ) : (
                  '-'
                ),
            },
            {
              colKey: 'validity',
              title: t('有效期'),
              width: 220,
              cell: ({ row }) => {
                const expiring = isExpiringSoon(row);
                return (
                  <Space direction='vertical' size={2}>
                    <span style={{ color: expiring ? 'var(--td-warning-color)' : undefined }}>
                      {`${formatDate(row.notBefore)} ~ ${formatDate(row.notAfter)}`}
                    </span>
                    {renderExpiry(row)}
                  </Space>
                );
              },
            },
            {
              colKey: 'status',
              title: t('状态'),
              width: 200,
              cell: ({ row }) => renderStatus(row),
            },
            {
              colKey: 'operation',
              title: t('操作'),
              width: 210,
              cell: ({ row }) => (
                <Space size={4}>
                  {row.status === 'ready' ? (
                    <Button size='small' variant='text' theme='primary' onClick={() => handleExport(row)}>
                      {t('导出')}
                    </Button>
                  ) : (
                    <Tooltip content={t('只有状态为“已就绪”的证书可以导出')}>
                      <Button size='small' variant='text' disabled>
                        {t('导出')}
                      </Button>
                    </Tooltip>
                  )}
                  {row.source === 'acme' && row.status !== 'issuing' && (
                    <Button size='small' variant='text' theme='primary' onClick={() => handleRenew(row)}>
                      {t('重新申请')}
                    </Button>
                  )}
                  <Button size='small' variant='text' theme='danger' onClick={() => confirmDelete(row)}>
                    {t('删除')}
                  </Button>
                </Space>
              ),
            },
          ]}
        />
      </Card>
      <CertForm key={formKey} visible={formVisible} onClose={() => setFormVisible(false)} onSaved={() => load()} />
    </>
  );
});
