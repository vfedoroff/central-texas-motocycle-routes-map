package catalog

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path"
	"slices"
	"strings"

	"go.yaml.in/yaml/v3"
)

const PostsDirRelPath = "content/posts"

type postFrontmatter struct {
	SchemaVersion *uint32  `yaml:"schema_version"`
	ID            *string  `yaml:"id"`
	Kind          *string  `yaml:"kind"`
	Title         *string  `yaml:"title"`
	Summary       *string  `yaml:"summary"`
	Author        *string  `yaml:"author"`
	PublishedOn   *string  `yaml:"published_on"`
	UpdatedOn     *string  `yaml:"updated_on"`
	Pinned        bool     `yaml:"pinned"`
	ExpiresOn     *string  `yaml:"expires_on"`
	Draft         bool     `yaml:"draft"`
	CoverPhoto    *Photo   `yaml:"cover_photo"`
	RelatedRoutes []string `yaml:"related_routes"`
	RelatedPlaces []string `yaml:"related_places"`
	States        []string `yaml:"states"`
	Tags          []string `yaml:"tags"`
}

func splitFrontmatter(raw, file string) (string, string, []Diagnostic) {
	trimmedBOM := strings.TrimPrefix(raw, "\ufeff")
	idx := strings.IndexByte(trimmedBOM, '\n')
	if idx < 0 {
		return "", "", []Diagnostic{errDiag("missing_post_frontmatter", file, nil, "post must begin with YAML frontmatter delimited by '---'")}
	}
	firstLine := trimmedBOM[:idx+1]
	if strings.TrimSpace(firstLine) != "---" {
		return "", "", []Diagnostic{errDiag("missing_post_frontmatter", file, nil, "post must begin with YAML frontmatter delimited by '---'")}
	}
	rest := trimmedBOM[idx+1:]
	offset := 0
	for offset < len(rest) {
		nl := strings.IndexByte(rest[offset:], '\n')
		var line string
		var next int
		if nl < 0 {
			line = rest[offset:]
			next = len(rest)
		} else {
			line = rest[offset : offset+nl+1]
			next = offset + nl + 1
		}
		if strings.TrimSpace(line) == "---" {
			return rest[:offset], rest[next:], nil
		}
		offset = next
	}
	return "", "", []Diagnostic{errDiag("unterminated_post_frontmatter", file, nil, "post frontmatter is missing closing '---'")}
}

func parsePostFile(root *os.Root, relPath string) (*BlogPost, []Diagnostic) {
	rawBytes, err := root.ReadFile(relPath)
	if err != nil {
		return nil, []Diagnostic{errDiag("unreadable_post", relPath, nil, err.Error())}
	}
	fmText, bodyRaw, diags := splitFrontmatter(string(rawBytes), relPath)
	if len(diags) > 0 {
		return nil, diags
	}

	var fm postFrontmatter
	dec := yaml.NewDecoder(bytes.NewBufferString(fmText))
	dec.KnownFields(true)
	if err := dec.Decode(&fm); err != nil {
		msg := err.Error()
		code := "invalid_post_frontmatter"
		if strings.Contains(msg, "not found in type") {
			code = "unknown_post_field"
		}
		return nil, []Diagnostic{errDiag(code, relPath, nil, msg)}
	}

	var missing []Diagnostic
	if fm.SchemaVersion == nil {
		missing = append(missing, errDiag("missing_post_field", relPath, nil, "missing required 'schema_version'"))
	}
	if fm.ID == nil {
		missing = append(missing, errDiag("missing_post_field", relPath, nil, "missing required 'id'"))
	}
	if fm.Kind == nil {
		missing = append(missing, errDiag("missing_post_field", relPath, nil, "missing required 'kind'"))
	}
	if fm.Title == nil {
		missing = append(missing, errDiag("missing_post_field", relPath, nil, "missing required 'title'"))
	}
	if fm.Summary == nil {
		missing = append(missing, errDiag("missing_post_field", relPath, nil, "missing required 'summary'"))
	}
	if fm.PublishedOn == nil {
		missing = append(missing, errDiag("missing_post_field", relPath, nil, "missing required 'published_on'"))
	}
	if len(missing) > 0 {
		return nil, missing
	}

	var kind PostKind
	switch *fm.Kind {
	case string(PostKindAnnouncement):
		kind = PostKindAnnouncement
	case string(PostKindStory):
		kind = PostKindStory
	default:
		return nil, []Diagnostic{errDiag("invalid_post_kind", relPath, nil, fmt.Sprintf("kind must be 'announcement' or 'story', got %q", *fm.Kind))}
	}

	if fm.CoverPhoto != nil {
		if fm.CoverPhoto.Path == "" || fm.CoverPhoto.Alt == "" || fm.CoverPhoto.Credit == "" || fm.CoverPhoto.Rights == "" {
			return nil, []Diagnostic{errDiag("invalid_cover_photo", relPath, nil, "cover_photo requires path, alt, credit, and rights")}
		}
	}

	relRoutes := fm.RelatedRoutes
	if relRoutes == nil {
		relRoutes = []string{}
	}
	relPlaces := fm.RelatedPlaces
	if relPlaces == nil {
		relPlaces = []string{}
	}
	tags := fm.Tags
	if tags == nil {
		tags = []string{}
	}

	return &BlogPost{
		SchemaVersion: *fm.SchemaVersion,
		ID:            *fm.ID,
		SourcePath:    relPath,
		Kind:          kind,
		Title:         *fm.Title,
		Summary:       *fm.Summary,
		Author:        fm.Author,
		PublishedOn:   *fm.PublishedOn,
		UpdatedOn:     fm.UpdatedOn,
		Pinned:        fm.Pinned,
		ExpiresOn:     fm.ExpiresOn,
		Draft:         fm.Draft,
		CoverPhoto:    fm.CoverPhoto,
		RelatedRoutes: relRoutes,
		RelatedPlaces: relPlaces,
		States:        fm.States,
		Tags:          tags,
		BodyMarkdown:  strings.TrimSpace(bodyRaw),
	}, nil
}

func LoadPosts(rootPath string) ([]BlogPost, []Diagnostic) {
	root, err := os.OpenRoot(rootPath)
	if err != nil {
		return nil, []Diagnostic{errDiag("unreadable_root", rootPath, nil, err.Error())}
	}
	defer func() { _ = root.Close() }()

	entries, err := fs.ReadDir(root.FS(), PostsDirRelPath)
	if err != nil {
		if errors.Is(err, fs.ErrNotExist) {
			return []BlogPost{}, nil
		}
		return nil, []Diagnostic{errDiag("unreadable_directory", PostsDirRelPath, nil, err.Error())}
	}

	var (
		files []string
		diags []Diagnostic
	)
	for _, e := range entries {
		full := path.Join(PostsDirRelPath, e.Name())
		if !e.IsDir() && strings.HasSuffix(e.Name(), ".md") {
			files = append(files, full)
		} else {
			diags = append(diags, errDiag("unknown_post_file", full, nil, "expected a Markdown (.md) post file"))
		}
	}
	slices.Sort(files)

	posts := make([]BlogPost, 0, len(files))
	for _, f := range files {
		post, pDiags := parsePostFile(root, f)
		diags = append(diags, pDiags...)
		if post != nil {
			posts = append(posts, *post)
		}
	}
	if len(diags) > 0 {
		return nil, diags
	}

	slices.SortFunc(posts, func(a, b BlogPost) int {
		if c := strings.Compare(b.PublishedOn, a.PublishedOn); c != 0 {
			return c
		}
		return strings.Compare(a.ID, b.ID)
	})
	return posts, nil
}

func ValidatePosts(posts []BlogPost, catalog *Collection, rootPath string) []Diagnostic {
	root, err := os.OpenRoot(rootPath)
	if err != nil {
		return []Diagnostic{errDiag("unreadable_root", rootPath, nil, err.Error())}
	}
	defer func() { _ = root.Close() }()

	routeIDs := make(map[string]struct{})
	placeIDs := make(map[string]struct{})
	if catalog != nil {
		for i := range catalog.Objects {
			switch catalog.Objects[i].Key.Kind {
			case ObjectKindRoute:
				routeIDs[catalog.Objects[i].Key.ID] = struct{}{}
			case ObjectKindPlace:
				placeIDs[catalog.Objects[i].Key.ID] = struct{}{}
			}
		}
	}

	var (
		diags   []Diagnostic
		seenIDs = make(map[string]struct{}, len(posts))
	)

	for _, post := range posts {
		if post.SchemaVersion != 1 {
			diags = append(diags, errDiag("unsupported_post_schema", post.SourcePath, nil, fmt.Sprintf("schema_version must be 1, got %d", post.SchemaVersion)))
		}
		if !isValidKebabID(post.ID, 0) {
			diags = append(diags, errDiag("invalid_post_id", post.SourcePath, nil, fmt.Sprintf("post id %q must be kebab-case ASCII", post.ID)))
		}
		if _, dup := seenIDs[post.ID]; dup {
			diags = append(diags, errDiag("duplicate_post_id", post.SourcePath, nil, fmt.Sprintf("duplicate post id %q", post.ID)))
		}
		seenIDs[post.ID] = struct{}{}

		if post.SourcePath != "" {
			base := path.Base(strings.ReplaceAll(post.SourcePath, "\\", "/"))
			stem := strings.TrimSuffix(base, path.Ext(base))
			if stem != post.ID {
				diags = append(diags, errDiag("filename_id_mismatch", post.SourcePath, nil, fmt.Sprintf("filename stem %q does not match id %q", stem, post.ID)))
			}
		}
		if strings.TrimSpace(post.Title) == "" {
			diags = append(diags, errDiag("empty_post_title", post.SourcePath, nil, "post title must not be empty"))
		}
		if strings.TrimSpace(post.Summary) == "" {
			diags = append(diags, errDiag("empty_post_summary", post.SourcePath, nil, "post summary must not be empty"))
		}
		if strings.TrimSpace(post.BodyMarkdown) == "" {
			diags = append(diags, errDiag("empty_post_body", post.SourcePath, nil, "post body markdown must not be empty"))
		}
		if _, ok := ParseDateOnly(post.PublishedOn); !ok {
			diags = append(diags, errDiag("invalid_post_date", post.SourcePath, nil, fmt.Sprintf("published_on %q must be YYYY-MM-DD", post.PublishedOn)))
		}
		if post.UpdatedOn != nil {
			if _, ok := ParseDateOnly(*post.UpdatedOn); !ok {
				diags = append(diags, errDiag("invalid_post_date", post.SourcePath, nil, fmt.Sprintf("updated_on %q must be YYYY-MM-DD", *post.UpdatedOn)))
			}
		}
		if post.ExpiresOn != nil {
			if _, ok := ParseDateOnly(*post.ExpiresOn); !ok {
				diags = append(diags, errDiag("invalid_post_date", post.SourcePath, nil, fmt.Sprintf("expires_on %q must be YYYY-MM-DD", *post.ExpiresOn)))
			}
		}
		for _, rid := range post.RelatedRoutes {
			if _, ok := routeIDs[rid]; !ok {
				diags = append(diags, errDiag("unknown_related_route", post.SourcePath, nil, fmt.Sprintf("related route %q does not exist in catalog", rid)))
			}
		}
		for _, pid := range post.RelatedPlaces {
			if _, ok := placeIDs[pid]; !ok {
				diags = append(diags, errDiag("unknown_related_place", post.SourcePath, nil, fmt.Sprintf("related place %q does not exist in catalog", pid)))
			}
		}
		if post.CoverPhoto != nil {
			if HasPathEscape(post.CoverPhoto.Path) {
				diags = append(diags, errDiag("path_traversal", post.SourcePath, nil, fmt.Sprintf("cover_photo path escapes root: %q", post.CoverPhoto.Path)))
			} else if info, err := root.Stat(post.CoverPhoto.Path); err != nil || info.IsDir() {
				diags = append(diags, errDiag("missing_cover_photo", post.SourcePath, nil, fmt.Sprintf("cover_photo file does not exist: %q", post.CoverPhoto.Path)))
			}
		}
	}

	return diags
}
