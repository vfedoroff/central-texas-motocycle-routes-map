package media

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"image"
	"image/jpeg"
	"image/png"
	"os"
	"path/filepath"
	"slices"

	xdraw "golang.org/x/image/draw"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/model"
)

const (
	maxInputBytes = 20 * 1024 * 1024
	maxPixels     = 40_000_000
	maxImageDim   = 10_000
	photoJPEGQual = 85
)

var photoTargetWidths = []int{480, 960, 1600}

// ProcessImage decodes a JPEG/PNG photo, strips metadata, generates responsive variants,
// writes them into mediaOutDir, and returns the OutputPhoto descriptor.
func ProcessImage(rootPath string, photo model.Photo, mediaOutDir string) (model.OutputPhoto, error) {
	if model.HasPathEscape(photo.Path) {
		return model.OutputPhoto{}, fmt.Errorf("photo path escapes root: %q", photo.Path)
	}
	fullPath := filepath.Join(rootPath, filepath.FromSlash(photo.Path))
	raw, err := os.ReadFile(fullPath)
	if err != nil {
		return model.OutputPhoto{}, fmt.Errorf("read photo %s: %w", photo.Path, err)
	}
	if len(raw) > maxInputBytes {
		return model.OutputPhoto{}, fmt.Errorf("photo %s exceeds max input size (%d bytes)", photo.Path, maxInputBytes)
	}

	cfg, format, err := image.DecodeConfig(bytes.NewReader(raw))
	if err != nil {
		return model.OutputPhoto{}, fmt.Errorf("decode photo config %s: %w", photo.Path, err)
	}
	if format != "jpeg" && format != "png" {
		return model.OutputPhoto{}, fmt.Errorf("unsupported photo format %q for %s (only jpeg/png allowed)", format, photo.Path)
	}
	if cfg.Width <= 0 || cfg.Height <= 0 || cfg.Width > maxImageDim || cfg.Height > maxImageDim {
		return model.OutputPhoto{}, fmt.Errorf("photo %s dimensions out of bounds: %dx%d", photo.Path, cfg.Width, cfg.Height)
	}
	if int64(cfg.Width)*int64(cfg.Height) > maxPixels {
		return model.OutputPhoto{}, fmt.Errorf("photo %s exceeds max pixel count", photo.Path)
	}

	src, _, err := image.Decode(bytes.NewReader(raw))
	if err != nil {
		return model.OutputPhoto{}, fmt.Errorf("decode photo %s: %w", photo.Path, err)
	}
	hasAlpha := imageHasTransparency(src)

	if err := os.MkdirAll(mediaOutDir, 0o755); err != nil {
		return model.OutputPhoto{}, fmt.Errorf("create media output dir: %w", err)
	}

	origW := src.Bounds().Dx()
	origH := src.Bounds().Dy()
	widths := make([]int, 0, len(photoTargetWidths)+1)
	for _, w := range photoTargetWidths {
		if w < origW {
			widths = append(widths, w)
		}
	}
	widths = append(widths, origW)
	slices.Sort(widths)
	widths = slices.Compact(widths)

	variants := make([]model.PhotoVariant, 0, len(widths))
	for _, w := range widths {
		dst := src
		actualW, actualH := origW, origH
		if w < origW {
			actualW = w
			actualH = max(1, int(float64(origH)*float64(w)/float64(origW)+0.5))
			scaled := image.NewNRGBA(image.Rect(0, 0, actualW, actualH))
			xdraw.CatmullRom.Scale(scaled, scaled.Bounds(), src, src.Bounds(), xdraw.Over, nil)
			dst = scaled
		}

		var buf bytes.Buffer
		ext := "jpg"
		if hasAlpha {
			ext = "png"
			if err := png.Encode(&buf, dst); err != nil {
				return model.OutputPhoto{}, err
			}
		} else {
			if err := jpeg.Encode(&buf, dst, &jpeg.Options{Quality: photoJPEGQual}); err != nil {
				return model.OutputPhoto{}, err
			}
		}
		encoded := buf.Bytes()
		sum := sha256.Sum256(encoded)
		filename := fmt.Sprintf("%s_%dx%d.%s", hex.EncodeToString(sum[:6]), actualW, actualH, ext)
		outPath := filepath.Join(mediaOutDir, filename)
		if err := writeFileAtomic(outPath, encoded); err != nil {
			return model.OutputPhoto{}, err
		}
		variants = append(variants, model.PhotoVariant{
			URL:    "/media/" + filename,
			Width:  uint32(actualW),
			Height: uint32(actualH),
		})
	}

	return model.OutputPhoto{
		Alt:      photo.Alt,
		Credit:   photo.Credit,
		Rights:   photo.Rights,
		Variants: variants,
	}, nil
}

func imageHasTransparency(img image.Image) bool {
	b := img.Bounds()
	for y := b.Min.Y; y < b.Max.Y; y++ {
		for x := b.Min.X; x < b.Max.X; x++ {
			_, _, _, a := img.At(x, y).RGBA()
			if a < 0xffff {
				return true
			}
		}
	}
	return false
}
