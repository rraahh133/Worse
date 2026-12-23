import {AbsoluteFill, useCurrentFrame} from "remotion";
import {tween} from "../motion";
import {useTheme} from "../theme";

export type Point = [number, number];

const at = (a: Point, b: Point, c: Point, t: number): Point => [
  (1 - t) ** 2 * a[0] + 2 * (1 - t) * t * b[0] + t ** 2 * c[0],
  (1 - t) ** 2 * a[1] + 2 * (1 - t) * t * b[1] + t ** 2 * c[1],
];

export const Comet = ({from, via, to, start, length = 24}: {from: Point; via: Point; to: Point; start: number; length?: number}) => {
  const frame = useCurrentFrame();
  const theme = useTheme();
  if (frame < start || frame > start + length + 8) return null;
  const head = tween(frame, start, length);
  const fade = 1 - tween(frame, start + length, 8);
  const trail = Array.from({length: 26}, (_, i) => at(from, via, to, Math.max(0, head - i * 0.011)));
  return (
    <AbsoluteFill style={{opacity: fade, mixBlendMode: "screen"}}>
      <svg width={1920} height={1080}>
        {trail.slice(1).map((point, i) => (
          <line key={i} x1={trail[i][0]} y1={trail[i][1]} x2={point[0]} y2={point[1]} stroke={theme.soft} strokeWidth={9 * (1 - i / 26)} strokeOpacity={1 - i / 26} strokeLinecap="round" />
        ))}
        <circle cx={trail[0][0]} cy={trail[0][1]} r={9} fill="#fff" style={{filter: `drop-shadow(0 0 14px ${theme.accent}) drop-shadow(0 0 34px ${theme.accent})`}} />
      </svg>
    </AbsoluteFill>
  );
};
