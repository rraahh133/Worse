import {useCurrentFrame} from "remotion";
import {tween} from "../motion";
import {useTheme} from "../theme";

export const Rings = () => {
  const frame = useCurrentFrame();
  const theme = useTheme();
  return (
    <svg width={1920} height={1080} style={{position: "absolute"}}>
      {[
        {r: 410, delay: 0, speed: 1.5, width: 5},
        {r: 540, delay: 8, speed: -0.9, width: 3},
      ].map((ring) => {
        const grow = tween(frame, ring.delay, 70, 0.45, 1);
        const length = 2 * Math.PI * ring.r;
        return (
          <g key={ring.r} opacity={tween(frame, ring.delay, 30)} transform={`translate(960 540) scale(${grow + frame * 0.0006}) rotate(${frame * ring.speed + ring.r})`}>
            <circle r={ring.r} fill="none" stroke={theme.accent} strokeOpacity={0.14} strokeWidth={ring.width} />
            <circle r={ring.r} fill="none" stroke={theme.soft} strokeWidth={ring.width} strokeLinecap="round" strokeDasharray={`${length * 0.34} ${length}`} style={{filter: `drop-shadow(0 0 12px ${theme.accent}) drop-shadow(0 0 40px ${theme.accent})`}} />
          </g>
        );
      })}
    </svg>
  );
};
