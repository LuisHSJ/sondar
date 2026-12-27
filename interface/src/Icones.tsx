import type { ReactNode } from "react";

type Tamanho = { t?: number };

function Icone({ t = 16, children }: Tamanho & { children: ReactNode }) {
  return (
    <svg viewBox="0 0 16 16" width={t} height={t} fill="none" stroke="currentColor" strokeWidth="1.4"
      strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {children}
    </svg>
  );
}

export const IconeHoje = () => (
  <Icone>
    <rect x="2" y="3" width="12" height="11" rx="2" />
    <path d="M2 6.5h12M5 1.5v3M11 1.5v3M5.5 10l1.7 1.7L10.5 8.6" />
  </Icone>
);

export const IconeAchar = () => (
  <Icone><circle cx="7" cy="7" r="4.5" /><path d="m10.5 10.5 3.5 3.5" /></Icone>
);

export const IconeEmpresas = () => (
  <Icone><path d="M2.5 14V3.5l6-1.5v12M8.5 6l5 1.5V14M1.5 14h13M5 6h1M5 8.5h1M5 11h1M11 9.5v.01M11 11.7v.01" /></Icone>
);

export const IconeFunil = () => (
  <Icone><path d="M2 3h12M4 6.7h8M6 10.3h4M7.3 14h1.4" /></Icone>
);

export const IconeResultados = () => (
  <Icone><path d="M3 14V9M8 14V2.5M13 14V6" /></Icone>
);

export const IconeCampanhas = () => (
  <Icone><path d="M2 3.5h12v8H7.5L4.5 14v-2.5H2zM5 6.3h6M5 8.7h4" /></Icone>
);

export const IconeNegocio = () => (
  <Icone><path d="M2.5 6.5V14h11V6.5M1.5 6 3 2.5h10L14.5 6a2 2 0 0 1-4.3 0 2.2 2.2 0 0 1-4.4 0A2 2 0 0 1 1.5 6zM6.5 14v-4h3v4" /></Icone>
);

export const IconeAjustes = () => (
  <Icone>
    <path d="M2 4.5h6M12 4.5h2M2 11.5h2M8 11.5h6" />
    <circle cx="10" cy="4.5" r="2" />
    <circle cx="6" cy="11.5" r="2" />
  </Icone>
);

export const IconeIa = () => (
  <Icone><rect x="4" y="4" width="8" height="8" rx="1.500" /><path d="M6.500 6.500h3v3h-3zM6 1.800V4M10 1.800V4M6 12v2.200M10 12v2.200M1.800 6H4M1.800 10H4M12 6h2.200M12 10h2.200" /></Icone>
);

export const IconeDados = () => (
  <Icone><ellipse cx="8" cy="3.800" rx="5.500" ry="2" /><path d="M2.500 3.800v8.400c0 1.100 2.500 2 5.500 2s5.500-.9 5.500-2V3.800M2.500 8c0 1.100 2.500 2 5.500 2s5.500-.9 5.500-2" /></Icone>
);

export const IconeVoltar = () => <Icone t={14}><path d="M9.5 3.5 5 8l4.5 4.5" /></Icone>;
export const IconeApagar = ({ t }: Tamanho) => <Icone t={t}><path d="M4 4l8 8M12 4l-8 8" /></Icone>;
export const IconeSubir = ({ t }: Tamanho) => <Icone t={t}><path d="m4 10 4-4 4 4" /></Icone>;
export const IconeDescer = ({ t }: Tamanho) => <Icone t={t}><path d="m4 6 4 4 4-4" /></Icone>;
export const IconeMais = ({ t }: Tamanho) => <Icone t={t}><path d="M8 3v10M3 8h10" /></Icone>;
/** Mostrar tudo que cabe no mapa. */
export const IconeEnquadrar = () => <Icone><path d="M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10" /></Icone>;
export const IconeMenos = () => <Icone><path d="M3 8h10" /></Icone>;
export const IconeArea = () => <Icone t={14}><path d="M2.5 5V2.5H5M8 2.5h1M12 2.5h1.500V5M13.5 8v1M13.5 12v1.500H12M9 13.5H8M5 13.5H2.5V12M2.5 9V8" /></Icone>;
export const IconePontos = () => <Icone><path d="M3.5 8h.01M8 8h.01M12.5 8h.01" strokeWidth="2.2" /></Icone>;
export const IconeAviso = ({ t }: Tamanho) => <Icone t={t}><path d="M8 2.2 14.3 13.3H1.7zM8 6.5v3.2M8 11.5v.01" /></Icone>;
export const IconeCerto = ({ t }: Tamanho) => <Icone t={t}><path d="m3 8.5 3.2 3.2L13 4.8" /></Icone>;
export const IconeBaixar = () => <Icone><path d="M8 2.5v7.500M4.800 7 8 10.200 11.200 7M3 13.500h10" /></Icone>;
export const IconeFora = () => <Icone t={14}><path d="M9 2.5h4.5V7M13.5 2.5l-6 6M11.5 9.5v3a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h3" /></Icone>;
export const IconeFone = () => <Icone t={14}><path d="M3 2.5h2.600l1.2 3-1.600 1.2a8.5 8.5 0 0 0 4.100 4.100l1.2-1.600 3 1.2V13a1 1 0 0 1-1 1A11.5 11.5 0 0 1 2 3.5a1 1 0 0 1 1-1z" /></Icone>;
/** O menu lateral: aberto ou só com ícones. */
export const IconeInforma = () => <Icone><circle cx="8" cy="8" r="6" /><path d="M8 7.3v3.700M8 5v.01" /></Icone>;
export const IconeMenu = () => <Icone><rect x="2" y="3" width="12" height="10" rx="2" /><path d="M6.2 3v10" /></Icone>;

export const IconeDia = ({ t }: Tamanho) => <Icone t={t}><rect x="2.5" y="3.5" width="11" height="10" rx="2" /><path d="M2.5 6.800h11M5.500 2v3M10.500 2v3" /></Icone>;
export const IconeRelogio = ({ t }: Tamanho) => <Icone t={t}><circle cx="8" cy="8" r="5.700" /><path d="M8 4.900V8l2.100 1.400" /></Icone>;
export const IconeEntrou = () => <Icone t={14}><path d="m11.500 4.500-7 7M10 11.500H4.500V6" /></Icone>;
export const IconeSaiu = () => <Icone t={14}><path d="m4.500 11.500 7-7M6 4.500h5.500V10" /></Icone>;
export const IconeNota = () => <Icone t={14}><path d="m3 13 .6-2.700 7.100-7.100a1.400 1.400 0 0 1 2 2l-7 7.200z" /></Icone>;
export const IconeArquivo = () => <Icone t={18}><path d="M9.500 2H4.500A1.500 1.500 0 0 0 3 3.500v9A1.500 1.500 0 0 0 4.500 14h7a1.500 1.500 0 0 0 1.500-1.500v-7zM9.500 2v3.500H13" /></Icone>;
export const IconeCarta = () => <Icone t={14}><rect x="2" y="3.500" width="12" height="9" rx="1.500" /><path d="m2.500 4.500 5.500 4.300 5.500-4.300" /></Icone>;
export const IconeEtapa = () => <Icone t={14}><path d="M2.500 8h10M9 4.500 12.500 8 9 11.500" /></Icone>;

/** O símbolo do app: o ponto do mapa, com dois cortes que formam o S. */
export const Simbolo = () => (
  <svg className="simbolo" viewBox="0 0 64 64" aria-hidden="true">
    <mask id="cortes-do-s" maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64">
      <path d="M0 0h64v64H0z" fill="#fff" />
      <path d="M66 18.5H27.5M-2 35.5h39.5" fill="none" stroke="#000" strokeWidth="7.6" strokeLinecap="round" />
    </mask>
    <path d="M32 62C21 49.5 9 39.5 9 26a23 23 0 0 1 46 0c0 13.5-12 23.5-23 36z" fill="currentColor" mask="url(#cortes-do-s)" />
  </svg>
);
