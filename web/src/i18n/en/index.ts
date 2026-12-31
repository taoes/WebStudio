import about from './about';
import common from './common';
import ddns from './ddns';
import fileservice from './fileservice';
import logs from './logs';
import overview from './overview';
import portforward from './portforward';
import security from './security';
import settings from './settings';
import webservice from './webservice';
import webterminal from './webterminal';
import wol from './wol';

/**
 * 英文字典：键为中文原文，值为英文。各模块各自维护一个文件，避免多人修改同一文件。
 * 同一中文在多个文件中出现时，后合并的覆盖先合并的（内容应保持一致）。
 */
const en: Record<string, string> = {
  ...about,
  ...common,
  ...ddns,
  ...fileservice,
  ...logs,
  ...overview,
  ...portforward,
  ...security,
  ...settings,
  ...webservice,
  ...webterminal,
  ...wol,
};

export default en;
