import React, { memo, useState } from 'react';
import { Button, Card, Form, Input, InputNumber, MessagePlugin, Select, Space, Switch, Textarea } from 'tdesign-react';
import { RefreshIcon, SaveIcon } from 'tdesign-icons-react';
import { useI18n } from 'i18n';

const { FormItem } = Form;

/**
 * 通知渠道草稿：统一使用 Webhook 发送通知，字段与 DDNS 的 Webhook 设置保持一致。
 * 当前后端尚未接入，本卡片只保存界面上的草稿，不会写入服务端配置。
 */
interface NotificationDraft {
  /** 是否启用通知。 */
  enabled: boolean;
  /** Webhook 接口地址，必须以 http:// 或 https:// 开头。 */
  url: string;
  /** 请求方法，与服务端支持的方法一致。 */
  method: string;
  /** 请求头，每行一个，格式为 `Key: Value`。 */
  headers: string;
  /** 请求体模板，可使用变量占位符。 */
  body: string;
  /** 失败后的重试次数，0 表示不重试。 */
  retries: number;
}

/** 请求方法选项，与服务端 webhook::is_supported_method 支持的方法一致。 */
const METHOD_OPTIONS = ['POST', 'GET', 'PUT', 'PATCH', 'DELETE'].map((value) => ({ label: value, value }));

/** 重试次数上限，与服务端 webhook::MAX_RETRIES 一致。 */
const MAX_RETRIES = 10;

const DEFAULT_DRAFT: NotificationDraft = {
  enabled: false,
  url: '',
  method: 'POST',
  headers: '',
  body: '{"event":"{event}","message":"{message}","time":"{time}"}',
  retries: 0,
};

/** 通知设置卡片：启用开关、Webhook 地址、请求方法、请求头、请求体模板与重试次数。 */
export default memo(() => {
  const { t } = useI18n();
  const [draft, setDraft] = useState<NotificationDraft>(DEFAULT_DRAFT);

  const update = <K extends keyof NotificationDraft>(key: K, value: NotificationDraft[K]) => {
    setDraft((prev) => ({ ...prev, [key]: value }));
  };

  // 后端未接入前，保存与测试都只给出提示，与页面其他未实现的功能保持一致。
  const notImplemented = () => MessagePlugin.info(t('暂未实现'));

  return (
    <Card title={t('通知设置')} bordered>
      <Form labelAlign='left' labelWidth={120}>
        <FormItem label={t('启用通知')}>
          <Switch value={draft.enabled} onChange={(value) => update('enabled', value as boolean)} />
        </FormItem>

        <FormItem label={t('Webhook 地址')}>
          <Input
            value={draft.url}
            placeholder='https://example.com/notify'
            onChange={(value) => update('url', String(value))}
          />
        </FormItem>

        <FormItem label={t('请求方法')}>
          <Select value={draft.method} options={METHOD_OPTIONS} onChange={(value) => update('method', String(value))} />
        </FormItem>

        <FormItem label={t('请求头')} help={t('每行一个，格式为 Key: Value')}>
          <Textarea
            value={draft.headers}
            autosize={{ minRows: 2, maxRows: 5 }}
            placeholder='Content-Type: application/json'
            onChange={(value) => update('headers', String(value))}
          />
        </FormItem>

        <FormItem label={t('请求体模板')} help={t('可用变量：{event} 事件类型、{message} 事件内容、{time} 发生时间')}>
          <Textarea
            value={draft.body}
            autosize={{ minRows: 3, maxRows: 8 }}
            onChange={(value) => update('body', String(value))}
          />
        </FormItem>

        <FormItem label={t('重试次数')} help={t('发送失败后的重试次数，最多 10 次')}>
          <InputNumber
            value={draft.retries}
            min={0}
            max={MAX_RETRIES}
            onChange={(value) => update('retries', Number(value) || 0)}
          />
        </FormItem>

        <FormItem>
          <Space>
            <Button icon={<SaveIcon />} theme='primary' onClick={notImplemented}>
              {t('保存')}
            </Button>
            <Button icon={<RefreshIcon />} variant='outline' onClick={notImplemented}>
              {t('发送测试')}
            </Button>
          </Space>
        </FormItem>
      </Form>
    </Card>
  );
});
