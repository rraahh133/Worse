import {useLayoutEffect, useRef} from "react";
import {useCurrentFrame} from "remotion";
import {useTheme} from "../theme";

const W = 384;
const H = 216;

export const Aurora = ({level}: {level: number}) => {
  const frame = useCurrentFrame();
  const theme = useTheme();
  const ref = useRef<HTMLCanvasElement>(null);

  useLayoutEffect(() => {
    const context = ref.current?.getContext("2d");
    if (!context) return;
    const image = context.createImageData(W, H);
    const t = frame / 30;
    for (let x = 0; x < W; x++) {
      const u = x / W;
      const first = 0.76 + 0.075 * Math.sin(u * 4.1 + t * 0.55) + 0.035 * Math.sin(u * 9.3 - t * 0.8);
      const second = 0.93 + 0.06 * Math.sin(u * 3.2 - t * 0.4 + 2) + 0.03 * Math.sin(u * 7.7 + t * 0.65);
      const glow = 0.5 + 0.5 * Math.sin(u * 5.2 - t * 0.7);
      const core = 0.5 + 0.5 * Math.sin(u * 3.4 + t * 0.45 + 1);
      for (let y = 0; y < H; y++) {
        const v = y / H;
        const haze = Math.exp(-(((v - first) / 0.24) ** 2));
        const ridge = Math.exp(-(((v - first) / 0.085) ** 2)) * (0.35 + 0.65 * glow);
        const low = Math.exp(-(((v - second) / 0.11) ** 2)) * (0.3 + 0.7 * core);
        const i = (y * W + x) * 4;
        for (let c = 0; c < 3; c++) {
          const value = theme.deep[c] * haze + theme.mid[c] * (ridge * 0.8 + low * 0.55) + theme.bright[c] * (ridge * glow * glow * 0.6 + low * core * 0.25);
          image.data[i + c] = Math.min(255, value * level);
        }
        image.data[i + 3] = 255;
      }
    }
    context.putImageData(image, 0, 0);
  }, [frame, level, theme]);

  return <canvas ref={ref} width={W} height={H} style={{position: "absolute", inset: -30, width: 1980, height: 1140, filter: "blur(14px)"}} />;
};
