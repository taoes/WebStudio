import { createSlice, PayloadAction } from '@reduxjs/toolkit';
import { ETheme } from 'types/index.d';
import { Color } from 'tvision-color';
import { CHART_COLORS, defaultColor } from 'configs/color';
import { generateColorMap, insertThemeStylesheet } from 'utils/color';
import { RootState } from '../store';
import { version } from '../../../package.json';

const namespace = 'global';

export enum ELayout {
  side = 1,
  top,
  mix,
  fullPage,
}

export interface IGlobalState {
  loading: boolean;
  collapsed: boolean;
  /**
   * 是否显示面包屑导航
   */
  setting: boolean;
  version: string;
  color: string;
  /**
   * 主题：深色 浅色
   */
  theme: ETheme;
  /**
   * 是否开启跟随系统主题
   */
  systemTheme: boolean;
  /**
   * 菜单（侧栏与顶部导航）的配色：明亮或黑暗。为 null 时跟随页面主题 theme。
   * 持久化在 localStorage 的 MENU_THEME_STORAGE_KEY 键下，缺省或取值非法时为 null。
   */
  menuTheme: ETheme | null;
  layout: ELayout;
  isFullPage: boolean;
  showHeader: boolean;
  showBreadcrumbs: boolean;
  showFooter: boolean;
  chartColors: Record<string, string>;
}

const defaultTheme = ETheme.light;

/** 菜单配色偏好在 localStorage 中的键名。 */
export const MENU_THEME_STORAGE_KEY = 'webstudio.menuTheme';

/**
 * 从 localStorage 读取菜单配色。读取失败或取值非法时返回 null（跟随页面主题）。
 */
const loadMenuTheme = (): ETheme | null => {
  try {
    const saved = window.localStorage.getItem(MENU_THEME_STORAGE_KEY);
    return saved === ETheme.light || saved === ETheme.dark ? saved : null;
  } catch {
    return null;
  }
};

const initialState: IGlobalState = {
  loading: true,
  collapsed: window.innerWidth < 1000, // 宽度小于1000 菜单闭合
  setting: false,
  version,
  theme: defaultTheme,
  systemTheme: false,
  menuTheme: loadMenuTheme(),
  layout: ELayout.side,
  isFullPage: false,
  color: defaultColor?.[0],
  showHeader: true,
  showBreadcrumbs: true,
  showFooter: true,
  chartColors: CHART_COLORS[defaultTheme],
};

// 创建带有命名空间的reducer
const globalSlice = createSlice({
  name: namespace,
  initialState,
  reducers: {
    toggleMenu: (state, action) => {
      if (action.payload === null) {
        state.collapsed = !state.collapsed;
      } else {
        state.collapsed = !!action.payload;
      }
    },
    toggleSetting: (state) => {
      state.setting = !state.setting;
    },
    toggleShowHeader: (state) => {
      state.showHeader = !state.showHeader;
    },
    toggleShowBreadcrumbs: (state) => {
      state.showBreadcrumbs = !state.showBreadcrumbs;
    },
    toggleShowFooter: (state) => {
      state.showFooter = !state.showFooter;
    },
    switchTheme: (state, action: PayloadAction<ETheme>) => {
      const finalTheme = action?.payload;
      // 切换 chart 颜色
      state.chartColors = CHART_COLORS[finalTheme];
      // 切换主题颜色
      state.theme = finalTheme;
      // 关闭跟随系统
      state.systemTheme = false;
      document.documentElement.setAttribute('theme-mode', finalTheme);
    },
    openSystemTheme: (state) => {
      const media = window.matchMedia('(prefers-color-scheme:dark)');
      if (media.matches) {
        const finalTheme = media.matches ? ETheme.dark : ETheme.light;
        state.chartColors = CHART_COLORS[finalTheme];
        // 切换主题颜色
        state.theme = finalTheme;
        state.systemTheme = true;
        document.documentElement.setAttribute('theme-mode', finalTheme);
      }
    },
    switchColor: (state, action) => {
      if (action?.payload) {
        state.color = action?.payload;
        const mode = state.theme;

        const hex = action?.payload;

        const { colors: newPalette, primary: brandColorIndex } = Color.getColorGradations({
          colors: [hex],
          step: 10,
          remainInput: false, // 是否保留输入 不保留会矫正不合适的主题色
        })[0];
        const newColorMap = generateColorMap(hex, newPalette, mode, brandColorIndex);
        insertThemeStylesheet(hex, newColorMap, mode);

        document.documentElement.setAttribute('theme-color', hex || '');
      }
    },
    switchLayout: (state, action) => {
      if (action?.payload) {
        state.layout = action?.payload;
      }
    },
    switchFullPage: (state, action) => {
      state.isFullPage = !!action?.payload;
    },
    /**
     * 设置菜单配色并写入 localStorage。传 null 表示跟随页面主题。
     */
    switchMenuTheme: (state, action: PayloadAction<ETheme | null>) => {
      const next = action.payload === ETheme.light || action.payload === ETheme.dark ? action.payload : null;
      state.menuTheme = next;
      try {
        if (next) {
          window.localStorage.setItem(MENU_THEME_STORAGE_KEY, next);
        } else {
          window.localStorage.removeItem(MENU_THEME_STORAGE_KEY);
        }
      } catch {
        // 无法写入时仅影响下次打开的记忆，本次切换仍然生效
      }
    },
  },
  extraReducers: () => {},
});

export const selectGlobal = (state: RootState) => state.global;

export const {
  toggleMenu,
  toggleSetting,
  toggleShowHeader,
  toggleShowBreadcrumbs,
  toggleShowFooter,
  switchTheme,
  switchColor,
  switchLayout,
  switchFullPage,
  switchMenuTheme,
  openSystemTheme,
} = globalSlice.actions;

export default globalSlice.reducer;
