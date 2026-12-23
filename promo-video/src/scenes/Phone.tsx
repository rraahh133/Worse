import {AbsoluteFill, Img, staticFile, useCurrentFrame} from "remotion";
import {enter, tween} from "../motion";
import {INK, MUTED, SANS, SERIF, useTheme} from "../theme";

export const Phone = () => {
  const frame = useCurrentFrame();
  const theme = useTheme();
  const arrive = tween(frame, 4, 34);
  return (
    <AbsoluteFill>
      <div style={{position: "absolute", left: 150, top: 330, width: 660, color: INK}}>
        <div style={{fontFamily: SERIF, fontSize: 84, lineHeight: 1.12, ...enter(frame, 10)}}>Steer it from your phone</div>
        {["Pair once with an 8-character code", "Follow and answer running sessions", "Messages encrypted between phone and computer"].map((line, i) => (
          <div key={line} style={{display: "flex", gap: 16, fontFamily: SANS, fontSize: 29, color: MUTED, marginTop: 30, ...enter(frame, 34 + i * 10)}}>
            <span style={{color: theme.accent}}>●</span>
            {line}
          </div>
        ))}
      </div>
      <AbsoluteFill style={{perspective: 1600}}>
        <Img src={staticFile("remote-phone.webp")} style={{position: "absolute", left: 910, top: 112, width: 890, borderRadius: 34, boxShadow: `0 40px 130px rgba(0,0,0,0.75), 0 0 80px ${theme.accent}30`, opacity: arrive, transform: `translateY(${(1 - arrive) * 220}px) rotateY(${-8 + frame * 0.04}deg)`}} />
      </AbsoluteFill>
    </AbsoluteFill>
  );
};
