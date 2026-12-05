import { AE } from "../constants";
import { trustedHTML } from '../trusted_types';
// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.



let activeLightbox: HTMLElement | null = null;
let activeKeyHandler: ((e: KeyboardEvent) => void) | null = null;
let currentGalleryElements: HTMLImageElement[] = [];
let currentGalleryIndex = 0;
let currentDisplayedImg: HTMLImageElement | null = null;
let touchStartX = 0;
let touchStartY = 0;

function createLightboxDialog(label: string): HTMLDivElement {
  const overlay = document.createElement('div');
  overlay.className = AE.CLASS_IMAGE_LIGHTBOX;
  overlay.setAttribute('role', 'dialog');
  overlay.setAttribute('aria-modal', 'true');
  overlay.setAttribute('aria-label', label);
  return overlay;
}

function activateLightbox(
  overlay: HTMLDivElement,
  extraCloseTarget?: Element,
): void {
  document.body.appendChild(overlay);
  activeLightbox = overlay;
  overlay.getBoundingClientRect();
  overlay.classList.add(AE.CLASS_IMAGE_LIGHTBOX_ACTIVE);

  overlay.addEventListener('click', (e: MouseEvent) => {
    if (e.target === overlay || e.target === extraCloseTarget) {
      closeLightbox();
    }
  });

  const keyHandler = (e: KeyboardEvent) => {
    if (!activeLightbox) return;
    if (e.key === 'Escape') {
      closeLightbox();
    } else if (e.key === 'ArrowLeft') {
      goToPrev();
    } else if (e.key === 'ArrowRight') {
      goToNext();
    }
  };
  activeKeyHandler = keyHandler;
  window.addEventListener('keydown', keyHandler);
}

export function openLightbox(img: HTMLImageElement): void {
  if (activeLightbox) return;

  const galleryGroup = img.getAttribute(AE.ATTR_GALLERY);
  if (galleryGroup) {
    const allMatching = Array.from(
      document.querySelectorAll(`img[${AE.ATTR_GALLERY}="${galleryGroup}"]`)
    ) as HTMLImageElement[];
    currentGalleryElements = allMatching.filter((el) => el.offsetParent !== null || el.offsetWidth > 0);
    currentGalleryIndex = currentGalleryElements.indexOf(img);
    if (currentGalleryIndex < 0) {
      currentGalleryElements = [img];
      currentGalleryIndex = 0;
    }
  } else {
    currentGalleryElements = [img];
    currentGalleryIndex = 0;
  }

  const originEl = currentGalleryElements[currentGalleryIndex];
  const firstRect = originEl.getBoundingClientRect();
  const fullResUrl = originEl.getAttribute(AE.ATTR_FULL_RES) || originEl.src;
  const overlay = createLightboxDialog(originEl.alt || 'Full resolution image preview');

  const fullImg = document.createElement('img');
  fullImg.src = originEl.src;
  fullImg.alt = originEl.alt || '';
  fullImg.style.top = `${firstRect.top}px`;
  fullImg.style.left = `${firstRect.left}px`;
  fullImg.style.width = `${firstRect.width}px`;
  fullImg.style.height = `${firstRect.height}px`;
  fullImg.style.margin = '0';

  overlay.appendChild(fullImg);
  currentDisplayedImg = fullImg;

  if (currentGalleryElements.length > 1) {
    const counterEl = document.createElement('div');
    counterEl.className = AE.CLASS_LIGHTBOX_COUNTER;
    counterEl.textContent = `${currentGalleryIndex + 1} / ${currentGalleryElements.length}`;
    overlay.appendChild(counterEl);

    const prevBtn = document.createElement('button');
    prevBtn.className = `${AE.CLASS_LIGHTBOX_NAV} ${AE.CLASS_LIGHTBOX_NAV_PREV}`;
    prevBtn.setAttribute('aria-label', 'Previous image');
    prevBtn.innerHTML = trustedHTML(`<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 18 9 12 15 6"></polyline></svg>`);
    prevBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      goToPrev();
    });
    overlay.appendChild(prevBtn);

    const nextBtn = document.createElement('button');
    nextBtn.className = `${AE.CLASS_LIGHTBOX_NAV} ${AE.CLASS_LIGHTBOX_NAV_NEXT}`;
    nextBtn.setAttribute('aria-label', 'Next image');
    nextBtn.innerHTML = trustedHTML(`<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="9 18 15 12 9 6"></polyline></svg>`);
    nextBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      goToNext();
    });
    overlay.appendChild(nextBtn);
  }

  activateLightbox(overlay, fullImg);
  positionImage(fullImg, originEl);

  if (fullResUrl && fullResUrl !== originEl.src) {
    const preloader = new window.Image();
    preloader.src = fullResUrl;
    preloader.onload = () => {
      if (activeLightbox === overlay && currentDisplayedImg === fullImg) {
        fullImg.src = fullResUrl;
      }
    };
  }

  overlay.addEventListener('touchstart', (e: TouchEvent) => {
    if (e.touches.length === 1) {
      touchStartX = e.touches[0].clientX;
      touchStartY = e.touches[0].clientY;
    }
  }, { passive: true });

  overlay.addEventListener('touchend', (e: TouchEvent) => {
    if (e.changedTouches.length === 1) {
      const deltaX = e.changedTouches[0].clientX - touchStartX;
      const deltaY = e.changedTouches[0].clientY - touchStartY;
      if (Math.abs(deltaX) > 45 && Math.abs(deltaX) > Math.abs(deltaY)) {
        if (deltaX > 0) {
          goToPrev();
        } else {
          goToNext();
        }
      } else if (deltaY > 80 && Math.abs(deltaY) > Math.abs(deltaX)) {
        closeLightbox();
      }
    }
  }, { passive: true });
}

function positionImage(imgEl: HTMLImageElement, sourceEl: HTMLImageElement) {
  const maxW = window.innerWidth * 0.92;
  const maxH = window.innerHeight * 0.92;
  const naturalW = sourceEl.naturalWidth || sourceEl.offsetWidth || 400;
  const naturalH = sourceEl.naturalHeight || sourceEl.offsetHeight || 300;
  const aspect = naturalW > 0 && naturalH > 0 ? naturalW / naturalH : 4 / 3;

  let targetW = maxW;
  let targetH = targetW / aspect;
  if (targetH > maxH) {
    targetH = maxH;
    targetW = targetH * aspect;
  }

  const targetLeft = (window.innerWidth - targetW) / 2;
  const targetTop = (window.innerHeight - targetH) / 2;

  imgEl.style.top = `${targetTop}px`;
  imgEl.style.left = `${targetLeft}px`;
  imgEl.style.width = `${targetW}px`;
  imgEl.style.height = `${targetH}px`;
}

function goToNext(): void {
  if (currentGalleryElements.length <= 1) return;
  goToIndex((currentGalleryIndex + 1) % currentGalleryElements.length);
}

function goToPrev(): void {
  if (currentGalleryElements.length <= 1) return;
  goToIndex((currentGalleryIndex - 1 + currentGalleryElements.length) % currentGalleryElements.length);
}

function goToIndex(newIndex: number): void {
  if (!activeLightbox || !currentDisplayedImg || newIndex === currentGalleryIndex) return;
  currentGalleryIndex = newIndex;

  const newSourceEl = currentGalleryElements[currentGalleryIndex];
  const fullResUrl = newSourceEl.getAttribute(AE.ATTR_FULL_RES) || newSourceEl.getAttribute('data-full-res') || newSourceEl.src;

  // Cross-fade image
  currentDisplayedImg.style.opacity = '0';
  setTimeout(() => {
    if (!activeLightbox || !currentDisplayedImg) return;
    currentDisplayedImg.src = newSourceEl.src;
    currentDisplayedImg.alt = newSourceEl.alt || '';
    positionImage(currentDisplayedImg, newSourceEl);
    currentDisplayedImg.style.opacity = '1';

    if (fullResUrl && fullResUrl !== newSourceEl.src) {
      const preloader = new window.Image();
      preloader.src = fullResUrl;
      preloader.onload = () => {
        if (activeLightbox && currentDisplayedImg && currentGalleryElements[currentGalleryIndex] === newSourceEl) {
          currentDisplayedImg.src = fullResUrl;
        }
      };
    }
  }, 120);

  const counterEl = activeLightbox.querySelector(`.${AE.CLASS_LIGHTBOX_COUNTER}`);
  if (counterEl) {
    counterEl.textContent = `${currentGalleryIndex + 1} / ${currentGalleryElements.length}`;
  }
}

export function closeLightbox(): void {
  if (!activeLightbox) return;
  if (activeKeyHandler) {
    window.removeEventListener('keydown', activeKeyHandler);
    activeKeyHandler = null;
  }
  const overlay = activeLightbox;
  const fullImg = currentDisplayedImg;
  const activeOriginEl = currentGalleryElements[currentGalleryIndex];

  overlay.classList.remove(AE.CLASS_IMAGE_LIGHTBOX_ACTIVE);
  if (fullImg && activeOriginEl) {
    const currentOriginRect = activeOriginEl.getBoundingClientRect();
    fullImg.style.top = `${currentOriginRect.top}px`;
    fullImg.style.left = `${currentOriginRect.left}px`;
    fullImg.style.width = `${currentOriginRect.width}px`;
    fullImg.style.height = `${currentOriginRect.height}px`;
  }

  setTimeout(() => {
    if (overlay.parentNode) {
      overlay.parentNode.removeChild(overlay);
    }
    if (activeOriginEl) {
      activeOriginEl.focus();
    }
    activeLightbox = null;
    currentDisplayedImg = null;
    currentGalleryElements = [];
  }, 250);
}

function openSvgLightbox(originSvg: SVGSVGElement): void {
  if (activeLightbox) return;
  const clone = originSvg.cloneNode(true);
  if (!(clone instanceof SVGSVGElement)) return;

  const overlay = createLightboxDialog(
    originSvg.getAttribute('aria-label') ?? 'Diagram preview',
  );
  const stage = document.createElement('div');
  stage.className = 'ae-lightbox-svg-stage';

  const vb = originSvg.viewBox.baseVal;
  const rect = originSvg.getBoundingClientRect();
  const baseW = vb && vb.width > 0 ? vb.width : rect.width || 640;
  const baseH = vb && vb.height > 0 ? vb.height : rect.height || 480;
  const initialScale = Math.max(
    Math.min(
      (window.innerWidth * 0.88) / baseW,
      (window.innerHeight * 0.82) / baseH,
    ),
    1,
  );

  clone.style.maxWidth = 'none';
  clone.style.maxHeight = 'none';
  const applyScale = (scale: number) => {
    clone.style.width = `${Math.round(baseW * scale)}px`;
    clone.style.height = `${Math.round(baseH * scale)}px`;
  };
  applyScale(initialScale);

  let zoomed = false;
  stage.addEventListener('click', (e: MouseEvent) => {
    e.stopPropagation();
    zoomed = !zoomed;
    stage.setAttribute('data-zoomed', String(zoomed));
    applyScale(zoomed ? initialScale * 1.85 : initialScale);
  });

  stage.appendChild(clone);
  overlay.appendChild(stage);
  activateLightbox(overlay);
}

export function initImages(ctx?: any): void {
  if ((window as any).__ae_images_initialized) return;
  (window as any).__ae_images_initialized = true;

  document.addEventListener('click', (e: MouseEvent) => {
    if (!(e.target instanceof Element)) return;
    const zoomableImg = e.target.closest(`[${AE.ATTR_ZOOMABLE}="true"]`);
    if (zoomableImg instanceof HTMLImageElement) {
      e.preventDefault();
      openLightbox(zoomableImg);
      return;
    }
    const nvSvg = e.target.closest('svg.ae-nv-svg');
    if (nvSvg instanceof SVGSVGElement) {
      e.preventDefault();
      openSvgLightbox(nvSvg);
    }
  });

  document.addEventListener('keydown', (e: KeyboardEvent) => {
    if (e.key === 'Enter' || e.key === ' ') {
      const target = document.activeElement;
      if (
        target instanceof HTMLImageElement &&
        target.getAttribute(AE.ATTR_ZOOMABLE) === 'true'
      ) {
        e.preventDefault();
        openLightbox(target);
      } else if (
        target instanceof SVGSVGElement &&
        target.classList.contains('ae-nv-svg')
      ) {
        e.preventDefault();
        openSvgLightbox(target);
      }
    }
  });
}

const imagesPlugin = {
  name: 'images',
  init: (ctx: any) => initImages(ctx),
  open: (img: HTMLImageElement) => openLightbox(img),
  close: () => closeLightbox(),
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.images = imagesPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('images', imagesPlugin);
  }
}
