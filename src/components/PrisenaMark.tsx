import { useId } from "react";

export function PrisenaMark() {
  const instanceId = useId().replaceAll(":", "");
  const id = (name: string) => `${instanceId}-${name}`;

  return (
    <span className="product-mark" aria-hidden="true">
      <svg
        className="product-mark__svg"
        viewBox="0 0 48 48"
        role="presentation"
        shapeRendering="geometricPrecision"
      >
        <defs>
          <linearGradient id={id("tile")} x1="5" y1="2" x2="43" y2="47" gradientUnits="userSpaceOnUse">
            <stop stopColor="var(--product-mark-tile-start)" />
            <stop offset="0.46" stopColor="var(--product-mark-tile-mid)" />
            <stop offset="1" stopColor="var(--product-mark-tile-end)" />
          </linearGradient>
          <linearGradient id={id("tile-rim")} x1="8" y1="3" x2="39" y2="47" gradientUnits="userSpaceOnUse">
            <stop stopColor="var(--product-mark-rim-start)" stopOpacity="0.58" />
            <stop offset="0.3" stopColor="var(--product-mark-rim-mid)" stopOpacity="0.14" />
            <stop offset="0.7" stopColor="#2558a6" stopOpacity="0.06" />
            <stop offset="1" stopColor="var(--product-mark-rim-end)" stopOpacity="0.6" />
          </linearGradient>
          <radialGradient
            id={id("ambient")}
            cx="0"
            cy="0"
            r="1"
            gradientTransform="translate(27 22) rotate(90) scale(25)"
          >
            <stop stopColor="var(--product-mark-ambient-start)" stopOpacity="0.22" />
            <stop offset="0.42" stopColor="var(--product-mark-ambient-mid)" stopOpacity="0.12" />
            <stop offset="1" stopColor="var(--product-mark-tile-end)" stopOpacity="0" />
          </radialGradient>

          <linearGradient id={id("glass-blue")} x1="7" y1="10" x2="17" y2="40" gradientUnits="userSpaceOnUse">
            <stop stopColor="var(--product-mark-glass-blue-highlight)" stopOpacity="0.78" />
            <stop offset="0.16" stopColor="var(--product-mark-glass-blue)" stopOpacity="0.48" />
            <stop offset="0.5" stopColor="#155bc8" stopOpacity="0.16" />
            <stop offset="0.8" stopColor="#0b337d" stopOpacity="0.34" />
            <stop offset="1" stopColor="#42d9ff" stopOpacity="0.54" />
          </linearGradient>
          <linearGradient id={id("glass-violet")} x1="14" y1="7" x2="25" y2="41" gradientUnits="userSpaceOnUse">
            <stop stopColor="var(--product-mark-glass-violet-highlight)" stopOpacity="0.82" />
            <stop offset="0.17" stopColor="var(--product-mark-glass-violet)" stopOpacity="0.52" />
            <stop offset="0.5" stopColor="#6e37d4" stopOpacity="0.18" />
            <stop offset="0.82" stopColor="#461b91" stopOpacity="0.37" />
            <stop offset="1" stopColor="#e05bff" stopOpacity="0.58" />
          </linearGradient>
          <linearGradient id={id("glass-teal")} x1="23" y1="11" x2="33" y2="39" gradientUnits="userSpaceOnUse">
            <stop stopColor="var(--product-mark-glass-teal-highlight)" stopOpacity="0.84" />
            <stop offset="0.17" stopColor="var(--product-mark-glass-teal)" stopOpacity="0.5" />
            <stop offset="0.5" stopColor="#087f88" stopOpacity="0.15" />
            <stop offset="0.82" stopColor="#07515f" stopOpacity="0.34" />
            <stop offset="1" stopColor="#52ffd2" stopOpacity="0.57" />
          </linearGradient>
          <linearGradient id={id("glass-side-blue")} x1="13" y1="10" x2="17" y2="39" gradientUnits="userSpaceOnUse">
            <stop stopColor="#bdf7ff" stopOpacity="0.5" />
            <stop offset="0.5" stopColor="#1261c3" stopOpacity="0.3" />
            <stop offset="1" stopColor="#19d7ff" stopOpacity="0.66" />
          </linearGradient>
          <linearGradient id={id("glass-side-violet")} x1="22" y1="8" x2="26" y2="41" gradientUnits="userSpaceOnUse">
            <stop stopColor="#f1ddff" stopOpacity="0.52" />
            <stop offset="0.5" stopColor="#6930b8" stopOpacity="0.34" />
            <stop offset="1" stopColor="#df63ff" stopOpacity="0.68" />
          </linearGradient>
          <linearGradient id={id("glass-side-teal")} x1="30" y1="11" x2="34" y2="39" gradientUnits="userSpaceOnUse">
            <stop stopColor="#d7fff7" stopOpacity="0.53" />
            <stop offset="0.5" stopColor="#087783" stopOpacity="0.3" />
            <stop offset="1" stopColor="#5bffd9" stopOpacity="0.66" />
          </linearGradient>

          <linearGradient id={id("beam")} x1="2" y1="24" x2="46" y2="24" gradientUnits="userSpaceOnUse">
            <stop stopColor="#ffb12f" />
            <stop offset="0.23" stopColor="#ff4a72" />
            <stop offset="0.47" stopColor="#f33aff" />
            <stop offset="0.7" stopColor="#6f6cff" />
            <stop offset="1" stopColor="#28f3ff" />
          </linearGradient>
          <linearGradient id={id("lens-side")} x1="33" y1="17" x2="43" y2="33" gradientUnits="userSpaceOnUse">
            <stop stopColor="#d8fbff" stopOpacity="0.46" />
            <stop offset="0.42" stopColor="#2388d7" stopOpacity="0.32" />
            <stop offset="0.76" stopColor="#112f72" stopOpacity="0.48" />
            <stop offset="1" stopColor="#36e7ff" stopOpacity="0.72" />
          </linearGradient>
          <linearGradient id={id("lens-body")} x1="32" y1="17" x2="40" y2="31" gradientUnits="userSpaceOnUse">
            <stop stopColor="var(--product-mark-lens-highlight)" stopOpacity="0.68" />
            <stop offset="0.2" stopColor="var(--product-mark-lens)" stopOpacity="0.38" />
            <stop offset="0.5" stopColor="#2662bd" stopOpacity="0.14" />
            <stop offset="0.78" stopColor="#092354" stopOpacity="0.4" />
            <stop offset="1" stopColor="#53ecff" stopOpacity="0.48" />
          </linearGradient>
          <radialGradient
            id={id("lens-core")}
            cx="0"
            cy="0"
            r="1"
            gradientTransform="translate(34.4 21.6) rotate(78) scale(9 5.1)"
          >
            <stop stopColor="#d5fbff" stopOpacity="0.44" />
            <stop offset="0.32" stopColor="#55b4f3" stopOpacity="0.15" />
            <stop offset="0.74" stopColor="#0b285e" stopOpacity="0.3" />
            <stop offset="1" stopColor="#06132f" stopOpacity="0.52" />
          </radialGradient>
          <radialGradient id={id("focus")} cx="0" cy="0" r="1">
            <stop stopColor="#eaffff" stopOpacity="0.96" />
            <stop offset="0.2" stopColor="#6fffff" stopOpacity="0.8" />
            <stop offset="0.52" stopColor="#8956ff" stopOpacity="0.38" />
            <stop offset="1" stopColor="#29ebff" stopOpacity="0" />
          </radialGradient>

          <path
            id={id("plate-blue")}
            d="M7.8 14.1C7.8 12.8 8.5 11.8 9.7 11.2L12.3 10C13.8 9.3 14.9 10.2 14.9 11.8V35.1C14.9 36.6 14.1 37.7 12.7 38.4L10.2 39.5C8.8 40.2 7.8 39.3 7.8 37.7Z"
          />
          <path
            id={id("plate-violet")}
            d="M14.7 11.8C14.7 10.3 15.5 9.2 16.9 8.5L20.2 7C22 6.2 23.4 7.2 23.4 9.1V37.8C23.4 39.5 22.5 40.7 20.9 41.5L17.8 42.9C16.1 43.7 14.7 42.7 14.7 40.8Z"
          />
          <path
            id={id("plate-teal")}
            d="M23 14.5C23 13.1 23.8 12.1 25 11.5L27.9 10.2C29.5 9.5 30.7 10.4 30.7 12.1V35.2C30.7 36.8 29.9 37.9 28.4 38.6L25.8 39.8C24.2 40.5 23 39.6 23 37.9Z"
          />

          <clipPath id={id("plate-blue-clip")}>
            <use href={`#${id("plate-blue")}`} />
          </clipPath>
          <clipPath id={id("plate-violet-clip")}>
            <use href={`#${id("plate-violet")}`} />
          </clipPath>
          <clipPath id={id("plate-teal-clip")}>
            <use href={`#${id("plate-teal")}`} />
          </clipPath>
          <clipPath id={id("lens-clip")}>
            <ellipse cx="35.7" cy="24" rx="5.55" ry="7.45" />
          </clipPath>
          <clipPath id={id("tile-clip")}>
            <rect x="1" y="1" width="46" height="46" rx="12" />
          </clipPath>

          <filter id={id("beam-glow")} x="-20%" y="-300%" width="140%" height="700%">
            <feGaussianBlur stdDeviation="1.35" />
          </filter>
          <filter id={id("edge-glow")} x="-80%" y="-30%" width="260%" height="160%">
            <feGaussianBlur stdDeviation="0.72" />
          </filter>
          <filter id={id("lens-glow")} x="-80%" y="-80%" width="260%" height="260%">
            <feGaussianBlur stdDeviation="1.05" />
          </filter>
          <filter id={id("soft-shadow")} x="-70%" y="-40%" width="240%" height="200%">
            <feDropShadow dx="0.45" dy="1.1" stdDeviation="1.1" floodColor="#010614" floodOpacity="0.66" />
          </filter>
          <filter
            id={id("liquid-blue")}
            x="0"
            y="0"
            width="48"
            height="48"
            filterUnits="userSpaceOnUse"
            colorInterpolationFilters="sRGB"
          >
            <feTurbulence type="fractalNoise" baseFrequency="0.052 0.17" numOctaves="2" seed="11" result="noise" />
            <feGaussianBlur in="noise" stdDeviation="0.22" result="soft-noise" />
            <feDisplacementMap in="SourceGraphic" in2="soft-noise" scale="1.1" xChannelSelector="R" yChannelSelector="G" />
          </filter>
          <filter
            id={id("liquid-violet")}
            x="0"
            y="0"
            width="48"
            height="48"
            filterUnits="userSpaceOnUse"
            colorInterpolationFilters="sRGB"
          >
            <feTurbulence type="fractalNoise" baseFrequency="0.065 0.13" numOctaves="2" seed="19" result="noise" />
            <feGaussianBlur in="noise" stdDeviation="0.28" result="soft-noise" />
            <feDisplacementMap in="SourceGraphic" in2="soft-noise" scale="1.35" xChannelSelector="R" yChannelSelector="B" />
          </filter>
          <filter
            id={id("liquid-teal")}
            x="0"
            y="0"
            width="48"
            height="48"
            filterUnits="userSpaceOnUse"
            colorInterpolationFilters="sRGB"
          >
            <feTurbulence type="fractalNoise" baseFrequency="0.046 0.2" numOctaves="2" seed="29" result="noise" />
            <feGaussianBlur in="noise" stdDeviation="0.2" result="soft-noise" />
            <feDisplacementMap in="SourceGraphic" in2="soft-noise" scale="0.95" xChannelSelector="B" yChannelSelector="G" />
          </filter>
          <filter
            id={id("liquid-lens")}
            x="0"
            y="0"
            width="48"
            height="48"
            filterUnits="userSpaceOnUse"
            colorInterpolationFilters="sRGB"
          >
            <feTurbulence type="fractalNoise" baseFrequency="0.055 0.14" numOctaves="2" seed="37" result="noise" />
            <feGaussianBlur in="noise" stdDeviation="0.32" result="soft-noise" />
            <feDisplacementMap in="SourceGraphic" in2="soft-noise" scale="1.5" xChannelSelector="R" yChannelSelector="B" />
          </filter>
        </defs>

        <rect x="1" y="1" width="46" height="46" rx="12" fill={`url(#${id("tile")})`} />
        <g clipPath={`url(#${id("tile-clip")})`}>
          <circle cx="27" cy="22" r="25" fill={`url(#${id("ambient")})`} />

          <path
            d="M2 24.5C13.5 23.7 24.6 24.7 45.8 23.9"
            stroke={`url(#${id("beam")})`}
            strokeWidth="5.2"
            strokeLinecap="round"
            opacity="0.5"
            filter={`url(#${id("beam-glow")})`}
          />
          <path
            d="M2 24.5C13.5 23.7 24.6 24.7 45.8 23.9"
            stroke={`url(#${id("beam")})`}
            strokeWidth="0.95"
            strokeLinecap="round"
            opacity="0.88"
          />

          <g filter={`url(#${id("soft-shadow")})`}>
            <use href={`#${id("plate-blue")}`} transform="translate(1 0.7)" fill={`url(#${id("glass-side-blue")})`} stroke="#2bc8ff" strokeOpacity="0.54" strokeWidth="0.62" />
            <use href={`#${id("plate-violet")}`} transform="translate(1.1 0.75)" fill={`url(#${id("glass-side-violet")})`} stroke="#b653ff" strokeOpacity="0.56" strokeWidth="0.64" />
            <use href={`#${id("plate-teal")}`} transform="translate(0.95 0.7)" fill={`url(#${id("glass-side-teal")})`} stroke="#36f2cd" strokeOpacity="0.56" strokeWidth="0.62" />
          </g>

          <g opacity="0.7" filter={`url(#${id("edge-glow")})`}>
            <use href={`#${id("plate-blue")}`} fill="none" stroke="#43c9ff" strokeWidth="1.55" />
            <use href={`#${id("plate-violet")}`} fill="none" stroke="#b464ff" strokeWidth="1.65" />
            <use href={`#${id("plate-teal")}`} fill="none" stroke="#48f4d3" strokeWidth="1.55" />
          </g>

          <use href={`#${id("plate-blue")}`} fill={`url(#${id("glass-blue")})`} stroke="#a4edff" strokeOpacity="0.86" strokeWidth="0.72" />
          <use href={`#${id("plate-violet")}`} fill={`url(#${id("glass-violet")})`} stroke="#e1c0ff" strokeOpacity="0.88" strokeWidth="0.76" />
          <use href={`#${id("plate-teal")}`} fill={`url(#${id("glass-teal")})`} stroke="#c7fff2" strokeOpacity="0.9" strokeWidth="0.74" />

          <g clipPath={`url(#${id("plate-blue-clip")})`} filter={`url(#${id("liquid-blue")})`}>
            <path d="M2 25C13.8 23.3 24.5 24.4 46 23.8" stroke="#ff487b" strokeWidth="2.5" strokeLinecap="round" opacity="0.58" />
            <path d="M2 24.2C14.2 23.9 24 24.8 46 24" stroke="#ffc04d" strokeWidth="0.58" strokeLinecap="round" opacity="0.95" />
            <path d="M2 25.1C14.2 24.7 24 25 46 24.3" stroke="#ff39dc" strokeWidth="0.48" strokeLinecap="round" opacity="0.82" />
          </g>
          <g clipPath={`url(#${id("plate-violet-clip")})`} filter={`url(#${id("liquid-violet")})`}>
            <path d="M2 25C13.8 23.3 24.5 24.4 46 23.8" stroke="#a64dff" strokeWidth="2.35" strokeLinecap="round" opacity="0.62" />
            <path d="M2 24.1C14.2 24.5 24 23.9 46 24" stroke="#ff60d6" strokeWidth="0.62" strokeLinecap="round" opacity="0.92" />
            <path d="M2 25.2C14.2 24.2 24 25.2 46 24.3" stroke="#6b8cff" strokeWidth="0.52" strokeLinecap="round" opacity="0.88" />
          </g>
          <g clipPath={`url(#${id("plate-teal-clip")})`} filter={`url(#${id("liquid-teal")})`}>
            <path d="M2 24.8C13.8 23.5 24.5 24.6 46 23.9" stroke="#2eeec8" strokeWidth="2.15" strokeLinecap="round" opacity="0.62" />
            <path d="M2 24C14.2 24.4 24 23.8 46 23.9" stroke="#6effff" strokeWidth="0.6" strokeLinecap="round" opacity="0.96" />
            <path d="M2 25.1C14.2 24.1 24 25.1 46 24.2" stroke="#637cff" strokeWidth="0.46" strokeLinecap="round" opacity="0.8" />
          </g>

          <g fill="none" strokeLinecap="round">
            <path d="M8.5 14.2C8.5 13.2 9.1 12.5 10 12.1L12.5 10.9C13.1 10.6 13.6 10.6 14 10.9" stroke="#ffffff" strokeOpacity="0.78" strokeWidth="0.56" />
            <path d="M15.5 11.9C15.5 10.8 16.1 10 17.2 9.5L20.5 8C21.2 7.7 21.8 7.7 22.3 8" stroke="#fff7ff" strokeOpacity="0.82" strokeWidth="0.6" />
            <path d="M23.8 14.6C23.8 13.6 24.4 12.9 25.3 12.4L28.1 11.2C28.8 10.9 29.4 11 29.8 11.3" stroke="#f1fffb" strokeOpacity="0.84" strokeWidth="0.58" />
            <path d="M14.1 14V34.8C14.1 36.2 13.4 37 12.3 37.6" stroke="#61e0ff" strokeOpacity="0.54" strokeWidth="0.5" />
            <path d="M22.5 11.3V37.4C22.5 38.8 21.8 39.8 20.5 40.4" stroke="#ee79ff" strokeOpacity="0.56" strokeWidth="0.52" />
            <path d="M29.8 14.4V34.9C29.8 36.2 29.2 37.1 28 37.7" stroke="#72ffe3" strokeOpacity="0.58" strokeWidth="0.5" />
          </g>

          <ellipse cx="36.75" cy="24.7" rx="5.65" ry="7.5" fill={`url(#${id("lens-side")})`} stroke="#3bdfff" strokeOpacity="0.68" strokeWidth="0.72" />
          <ellipse cx="36.75" cy="24.7" rx="6.2" ry="8" fill="#36d8ff" fillOpacity="0.11" filter={`url(#${id("lens-glow")})`} />
          <ellipse cx="35.7" cy="24" rx="5.55" ry="7.45" fill={`url(#${id("lens-body")})`} stroke="#b8f5ff" strokeOpacity="0.94" strokeWidth="0.82" />
          <ellipse cx="35.7" cy="24" rx="4.45" ry="6.1" fill={`url(#${id("lens-core")})`} stroke="#dcfbff" strokeOpacity="0.44" strokeWidth="0.42" />

          <g clipPath={`url(#${id("lens-clip")})`} filter={`url(#${id("liquid-lens")})`}>
            <path d="M2 24.9C14 23.6 25.8 24.7 46 23.8" stroke="#30e9ff" strokeWidth="2.8" strokeLinecap="round" opacity="0.58" />
            <path d="M2 23.8C14 24.6 26 23.3 46 24" stroke="#e85bff" strokeWidth="0.62" strokeLinecap="round" opacity="0.88" />
            <path d="M2 25C14 24.2 26 25.2 46 24.2" stroke="#6f7bff" strokeWidth="0.52" strokeLinecap="round" opacity="0.86" />
            <path d="M2 24.3C14 24.1 26 24.1 46 23.95" stroke="#d6ffff" strokeWidth="0.48" strokeLinecap="round" opacity="0.94" />
          </g>

          <path d="M32.3 19.2C33.3 17.7 35 17 36.7 17.3" fill="none" stroke="#ffffff" strokeOpacity="0.78" strokeWidth="0.58" strokeLinecap="round" />
          <path d="M39.7 26.3C39.3 29.3 37.5 31 35.5 31.4" fill="none" stroke="#58efff" strokeOpacity="0.6" strokeWidth="0.52" strokeLinecap="round" />

          <path d="M35.7 24C39.5 24 42.8 24 46 23.95" stroke="#31ecff" strokeWidth="2.5" strokeLinecap="round" opacity="0.46" filter={`url(#${id("beam-glow")})`} />
          <path d="M35.7 24C39.5 24 42.8 24 46 23.95" stroke="#86fbff" strokeWidth="0.72" strokeLinecap="round" opacity="0.96" />

          <ellipse cx="35.7" cy="24" rx="2.75" ry="3.55" fill={`url(#${id("focus")})`} opacity="0.78" />
          <path d="M33.1 24h5.1M35.7 21.6v4.8" stroke="#eaffff" strokeOpacity="0.78" strokeWidth="0.46" strokeLinecap="round" />
          <circle cx="35.7" cy="24" r="0.56" fill="#eaffff" fillOpacity="0.94" />
        </g>

        <rect x="1.4" y="1.4" width="45.2" height="45.2" rx="11.6" fill="none" stroke={`url(#${id("tile-rim")})`} strokeWidth="0.82" />
        <path d="M9.5 3.3h23.8c6.5 0 10 3.1 11.4 8.1" fill="none" stroke="#e3f4ff" strokeOpacity="0.18" strokeWidth="0.72" strokeLinecap="round" />
      </svg>
    </span>
  );
}
