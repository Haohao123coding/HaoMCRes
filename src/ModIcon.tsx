import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

type ModFile = { name: string };

// List rows and details share the same file object from the current resource list.
const iconRequests = new WeakMap<ModFile, Promise<Blob | null>>();

function loadIcon(instancePath: string, mod: ModFile) {
  let request = iconRequests.get(mod);
  if (!request) {
    request = invoke<ArrayBuffer | number[]>("read_mod_icon", { instancePath, name: mod.name })
      .then((data) => {
        const bytes = Array.isArray(data) ? new Uint8Array(data) : data;
        return bytes.byteLength ? new Blob([bytes], { type: "image/png" }) : null;
      })
      .catch(() => null);
    iconRequests.set(mod, request);
  }
  return request;
}

export default function ModIcon({ instancePath, mod }: { instancePath: string; mod: ModFile }) {
  const iconRef = useRef<HTMLSpanElement>(null);
  const [image, setImage] = useState<{ mod: ModFile; url: string } | null>(null);

  useEffect(() => {
    const icon = iconRef.current;
    if (!icon) return;

    let active = true;
    let url: string | undefined;
    const observer = new IntersectionObserver(([entry]) => {
      if (!entry?.isIntersecting) return;

      observer.disconnect();
      void loadIcon(instancePath, mod).then((blob) => {
        if (active && blob) {
          url = URL.createObjectURL(blob);
          setImage({ mod, url });
        }
      });
    });
    observer.observe(icon);

    return () => {
      active = false;
      observer.disconnect();
      if (url) URL.revokeObjectURL(url);
    };
  }, [instancePath, mod]);

  return (
    <span ref={iconRef} className="mod-icon" aria-hidden="true">
      {image?.mod === mod && <img src={image.url} alt="" onError={() => setImage(null)} />}
    </span>
  );
}
