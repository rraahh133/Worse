import {CSSProperties, ReactNode} from "react";
import {Img, staticFile, useCurrentFrame} from "remotion";
import {enter} from "../motion";
import {INK, LINE, MUTED, PANEL, SANS, SERIF} from "../theme";

export const Card = ({children, style}: {children?: ReactNode; style?: CSSProperties}) => (
  <div style={{position: "absolute", background: PANEL, border: `1.5px solid ${LINE}`, borderRadius: 22, boxShadow: "0 30px 90px rgba(0,0,0,0.55)", fontFamily: SANS, color: INK, ...style}}>{children}</div>
);

export const Icon = ({size}: {size: number}) => <Img src={staticFile("app-icon.svg")} style={{width: size, height: size}} />;

export const Headline = ({title, sub, start = 6, top = 92}: {title: string; sub?: string; start?: number; top?: number}) => {
  const frame = useCurrentFrame();
  return (
    <div style={{position: "absolute", top, width: 1920, textAlign: "center", color: INK}}>
      <div style={{fontFamily: SERIF, fontSize: 76, lineHeight: 1.1, ...enter(frame, start)}}>{title}</div>
      {sub ? <div style={{fontFamily: SANS, fontSize: 28, color: MUTED, marginTop: 14, ...enter(frame, start + 8)}}>{sub}</div> : null}
    </div>
  );
};
