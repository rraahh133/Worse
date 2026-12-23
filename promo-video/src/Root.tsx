import {Composition} from "remotion";
import {Promo} from "./Promo";
import {FPS, TOTAL} from "./timeline";

export const Root = () => (
  <>
    <Composition id="Promo" component={Promo} durationInFrames={TOTAL} fps={FPS} width={1920} height={1080} defaultProps={{theme: "lime" as const}} />
    <Composition id="PromoBlue" component={Promo} durationInFrames={TOTAL} fps={FPS} width={1920} height={1080} defaultProps={{theme: "blue" as const}} />
  </>
);
