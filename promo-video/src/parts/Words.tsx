import {CSSProperties} from "react";
import {useCurrentFrame} from "remotion";
import {enter} from "../motion";

export const Letters = ({text, start, step = 2, style}: {text: string; start: number; step?: number; style?: CSSProperties}) => {
  const frame = useCurrentFrame();
  return (
    <span style={{whiteSpace: "pre", ...style}}>
      {[...text].map((letter, i) => (
        <span key={i} style={{display: "inline-block", ...enter(frame, start + i * step, 18, 14)}}>
          {letter}
        </span>
      ))}
    </span>
  );
};
