import { useEffect, useState } from 'react';
import { fetchProtectedBlob } from '../api/client';

interface ProtectedImageProps {
  alt: string;
  src: string;
}

export default function ProtectedImage({ alt, src }: ProtectedImageProps) {
  const [objectUrl, setObjectUrl] = useState<string | null>(null);
  const [hasError, setHasError] = useState(false);

  useEffect(() => {
    let active = true;
    let createdObjectUrl: string | null = null;
    setObjectUrl(null);
    setHasError(false);

    async function loadImage() {
      try {
        const blob = await fetchProtectedBlob(src);
        createdObjectUrl = URL.createObjectURL(blob);
        if (active) {
          setObjectUrl(createdObjectUrl);
        } else {
          URL.revokeObjectURL(createdObjectUrl);
          createdObjectUrl = null;
        }
      } catch {
        if (active) {
          setHasError(true);
        }
      }
    }

    void loadImage();

    return () => {
      active = false;
      if (createdObjectUrl) {
        URL.revokeObjectURL(createdObjectUrl);
      }
    };
  }, [src]);

  if (objectUrl) {
    return <img alt={alt} src={objectUrl} />;
  }

  return (
    <div
      aria-label={alt}
      className={`protected-image-state${hasError ? ' protected-image-error' : ''}`}
      role="img"
    >
      {hasError ? 'Photo unavailable' : 'Loading photo...'}
    </div>
  );
}
