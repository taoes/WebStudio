declare module '*.avif' {
  export default src as string;
}

declare module '*.bmp' {
  export default src as string;
}

declare module '*.gif' {
  export default src as string;
}

declare module '*.jpg' {
  export default src as string;
}

declare module '*.jpeg' {
  export default src as string;
}

declare module '*.png' {
  export default src as string;
}

declare module '*.webp' {
  export default src as string;
}

declare module '*.svg' {
  export default src as string;
}
declare module '*.svg?component' {
  export default src as string;
}
declare module '*.module.css' {
  export default classes as { readonly [key: string]: string };
}

declare module '*.module.less' {
  export default classes as { readonly [key: string]: string };
}

declare module '*.less' {
  export default classes as { readonly [key: string]: string };
}

declare module 'tvision-color';

declare interface ImportMeta {
  env: {
    MODE: 'development' | 'test' | 'release' | 'mock' | 'site';
    /** 后端接口基地址（来自 .env / .env.development 的 VITE_API_BASE_URL），空字符串表示同源。 */
    VITE_API_BASE_URL?: string;
  };
}
