interface Props {
  values: number[];
  color: string;
  height?: number;
  width?: number;
}

export function Sparkline({ values, color, height = 26, width = 76 }: Props) {
  const pts = values.length >= 2 ? values : [0, 0];
  const max = Math.max(...pts, 1);
  const min = 0;
  const range = Math.max(max - min, 1);
  const padY = 3;
  const usableH = height - padY * 2;
  const stepX = width / Math.max(pts.length - 1, 1);

  const coords = pts.map((v, i) => {
    const x = i * stepX;
    const y = padY + usableH - ((v - min) / range) * usableH;
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  });

  const linePoints = coords.join(" ");
  const areaPoints = `0,${height} ${linePoints} ${width},${height}`;
  const gradId = `spk-${color.replace(/[^a-zA-Z0-9]/g, "")}`;

  return (
    <svg
      className="sparkline"
      width={width}
      height={height}
      viewBox={`0 0 ${width} ${height}`}
      aria-hidden="true"
    >
      <defs>
        <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={color} stopOpacity="0.28" />
          <stop offset="100%" stopColor={color} stopOpacity="0.02" />
        </linearGradient>
      </defs>
      <polygon points={areaPoints} fill={`url(#${gradId})`} />
      <polyline
        points={linePoints}
        fill="none"
        stroke={color}
        strokeWidth="1.75"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}
