import React, { memo, useEffect, useState, type ComponentType } from 'react';
import { Card, Tag } from 'tdesign-react';
import {
  CertificateIcon,
  DashboardIcon,
  FileIcon,
  InfoCircleIcon,
  LaptopIcon,
  LayersIcon,
  ShieldErrorIcon,
  ViewModuleIcon,
} from 'tdesign-icons-react';
import { useAppSelector } from 'modules/store';
import { selectGlobal } from 'modules/global';
import { useI18n } from 'i18n';
import { getHealth } from 'services/health';
import Style from './about.module.less';

/** MIT 许可证说明页，关于页底部链接到这里；完整文本见仓库根目录的 LICENSE 文件。 */
const MIT_LICENSE_URL = 'https://opensource.org/license/mit';

/**
 * 功能卡片的数据：图标、名称与一句话说明。
 * 名称与图标沿用侧边菜单中对应功能的设置，便于用户对照查找。
 */
interface IFeatureItem {
  /** 图标组件 */
  icon: ComponentType<{ className?: string }>;
  /** 功能名称（已翻译） */
  name: string;
  /** 功能说明（已翻译），只描述代码中已实现的能力 */
  desc: string;
}

/**
 * 关于页：价值与目标、性能与架构、功能概览，以及 MIT 开源协议说明。
 *
 * 内容只陈述代码中已经实现的事实，不与其他项目做比较，也不给出未经实测的性能数字。
 * 版本号分两处读取：前端取自 web/package.json（经 global 模块注入的 version），
 * 后端通过 /api/health 返回的 version（取自 server/Cargo.toml）。
 */
export default memo(() => {
  const { t } = useI18n();
  const globalState = useAppSelector(selectGlobal);
  const frontendVersion = globalState.version;

  // 后端版本号：null 表示尚未返回；请求失败时单独标记，避免一直显示“获取中”。
  const [serverVersion, setServerVersion] = useState<string | null>(null);
  const [serverFailed, setServerFailed] = useState(false);

  useEffect(() => {
    // 页面切走后丢弃迟到的响应，避免卸载后仍然更新状态
    let active = true;
    getHealth()
      .then((data) => {
        if (active) {
          setServerVersion(data.version || '');
        }
      })
      .catch(() => {
        if (active) {
          setServerFailed(true);
        }
      });
    return () => {
      active = false;
    };
  }, []);

  let backendText: string;
  if (serverFailed) {
    backendText = t('获取失败');
  } else if (serverVersion === null) {
    backendText = t('获取中…');
  } else {
    backendText = serverVersion ? `v${serverVersion}` : t('未知');
  }

  // 功能列表放在渲染函数内生成，切换语言后文字随之更新
  const features: IFeatureItem[] = [
    {
      icon: DashboardIcon,
      name: t('总览'),
      desc: t('实时展示系统 CPU、内存与网速，并汇总各功能模块的配置数、启用数与运行数。'),
    },
    {
      icon: LayersIcon,
      name: t('端口转发'),
      desc: t('配置 TCP 与 UDP 转发规则，支持启用与停用，并查看连接数、流量统计与访问日志。'),
    },
    {
      icon: ViewModuleIcon,
      name: t('动态域名'),
      desc: t('维护 DDNS 任务与域名记录，支持手动同步、查看同步日志，以及 IP 选择匹配测试。'),
    },
    {
      icon: CertificateIcon,
      name: t('SSL证书'),
      desc: t(
        '导入 PEM 证书（上传文件或粘贴内容），通过 ACME DNS-01 自动申请与续期，验证记录使用 Cloudflare API 令牌创建。证书目前用于集中管理，尚未接入 TLS 终止。',
      ),
    },
    {
      icon: FileIcon,
      name: t('文件服务'),
      desc: t('管理共享目录与用户，提供 WebDAV、FTP 与 DLNA 媒体服务。'),
    },
    {
      icon: ShieldErrorIcon,
      name: t('IP访问管理'),
      desc: t('设置白名单或黑名单模式，限制可以访问本服务的来源 IP 地址，并分别维护两类名单。'),
    },
    {
      icon: LaptopIcon,
      name: t('网络唤醒'),
      desc: t('保存设备的网卡 MAC 地址，在局域网内发送魔术包唤醒主机。'),
    },
    {
      icon: InfoCircleIcon,
      name: t('程序日志'),
      desc: t('查看服务运行日志，便于排查问题。'),
    },
  ];

  return (
    <div className={Style.wrap}>
      <Card bordered>
        <div className={Style.hero}>
          <h1 className={Style.title}>WebStudio</h1>
          <p className={Style.subtitle}>{t('网络服务管理后台')}</p>
          <div className={Style.tags}>
            <Tag variant='light' theme='primary'>
              {t('前端版本')} v{frontendVersion}
            </Tag>
            <Tag variant='light' theme='primary'>
              {t('后端版本')} {backendText}
            </Tag>
            <Tag variant='light' theme='success'>
              MIT License
            </Tag>
          </div>
        </div>
      </Card>

      <Card bordered title={t('价值与目标')}>
        <h3 className={Style.blockTitle}>{t('价值')}</h3>
        <p className={Style.paragraph}>
          {t(
            '把端口转发、动态域名、文件服务、SSL 证书、IP 访问管理与网络唤醒等常用网络能力集中到同一个后台，减少在多个工具之间来回切换的成本。',
          )}
        </p>

        <h3 className={Style.blockTitle}>{t('目标')}</h3>
        <p className={Style.paragraph}>
          {t('让网络服务的配置与管理都能在一个统一的管理后台中完成，做到简单、集中、可查看。')}
        </p>
      </Card>

      <Card bordered title={t('性能与架构')}>
        <ul className={Style.list}>
          <li>
            {t(
              '后端使用 Rust 编写，基于 Tokio 异步运行时与 Axum Web 框架；端口转发的 TCP、UDP 监听器各自以异步任务运行。',
            )}
          </li>
          <li>{t('前端构建产物由后端直接托管，部署时只需启动后端进程，即可通过浏览器访问管理界面。')}</li>
          <li>{t('前端为 Vite 构建的静态资源，页面按路由懒加载，进入某个功能时才加载对应的代码。')}</li>
          <li>
            {t(
              '总览页的系统采样在服务端每 2 秒进行一次并保留约 30 分钟的历史样本，页面只增量拉取新样本，不重复传输历史数据。',
            )}
          </li>
        </ul>
        <p className={Style.note}>
          {t(
            '本页未给出吞吐量、连接数或资源占用的具体数值。实际表现取决于硬件与网络环境，可在总览页观察自身的运行情况。',
          )}
        </p>
      </Card>

      <Card bordered title={t('功能概览')}>
        <div className={Style.grid}>
          {features.map((feature) => {
            const Icon = feature.icon;
            return (
              <div key={feature.name} className={Style.feature}>
                <Icon className={Style.featureIcon} />
                <div>
                  <div className={Style.featureName}>{feature.name}</div>
                  <div className={Style.featureDesc}>{feature.desc}</div>
                </div>
              </div>
            );
          })}
        </div>
      </Card>

      <Card bordered title={t('开源协议')}>
        <p className={Style.paragraph}>
          {t(
            '本项目基于 MIT License 开源。你可以免费使用、复制、修改、合并、发布、分发、再授权及销售本软件的副本，但须在所有副本或实质部分中保留版权声明与许可声明。软件按“原样”提供，不附带任何明示或暗示的担保。',
          )}
        </p>
        <p className={Style.paragraph}>
          {t('完整许可证文本见项目根目录的 LICENSE 文件。')}{' '}
          <a className={Style.link} href={MIT_LICENSE_URL} target='_blank' rel='noreferrer'>
            {t('MIT 许可证说明')}
          </a>
        </p>
      </Card>
    </div>
  );
});
