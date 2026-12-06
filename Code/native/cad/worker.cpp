/**
 * @file worker.cpp
 * @brief OCCT를 직접 호출하여 저장 개정의 B-rep, STEP과 표시 메시를 생성한다.
 */

#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRep_Builder.hxx>
#include <BRepBndLib.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepGProp.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRepPrimAPI_MakeBox.hxx>
#include <BRepPrimAPI_MakeCylinder.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRepTools.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <GProp_GProps.hxx>
#include <Interface_Static.hxx>
#include <Message.hxx>
#include <Message_Messenger.hxx>
#include <Poly_Triangulation.hxx>
#include <STEPCAFControl_Reader.hxx>
#include <STEPCAFControl_Writer.hxx>
#include <STEPControl_Controller.hxx>
#include <Standard_Failure.hxx>
#include <Standard_Version.hxx>
#include <TCollection_ExtendedString.hxx>
#include <TDataStd_Name.hxx>
#include <TDocStd_Document.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Builder.hxx>
#include <TopoDS_Compound.hxx>
#include <XCAFApp_Application.hxx>
#include <XCAFDoc_DocumentTool.hxx>
#include <XCAFDoc_ShapeTool.hxx>
#include <gp_Ax2.hxx>
#include <gp_Ax1.hxx>
#include <gp_Circ.hxx>
#include <gp_Dir.hxx>
#include <gp_Pnt.hxx>
#include <gp_Trsf.hxx>
#include <gp_Pln.hxx>
#include <gp_Vec.hxx>
#include <nlohmann/json.hpp>
#include "assembly.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <limits>
#include <map>
#include <numbers>
#include <optional>
#include <stdexcept>
#include <string>
#include <unordered_set>
#include <vector>

namespace
{
using Json = nlohmann::json;
namespace fs = std::filesystem;

constexpr double MinimumSize = 1e-5;
constexpr double Tolerance = 1e-6;
constexpr double LinearDeflection = 0.05;
constexpr double AngularDeflection = 0.15;
constexpr double Pi = std::numbers::pi_v<double>;

struct Body
{
    std::string id;
    std::string layer;
    std::string role;
    std::vector<std::string> sources;
    TopoDS_Shape shape;
    Json stored_step{};
    std::optional<StoredStep> assembly{};
    TopLoc_Location stored_placement{};
};

struct ViaContact
{
    std::string barrel;
    std::string pad;
};

void require(bool condition, const char* message)
{
    if (!condition)
    {
        throw std::runtime_error(message);
    }
}

class ContactError : public std::runtime_error
{
public:
    using std::runtime_error::runtime_error;
};

void require_contact(bool condition, const char* message)
{
    if (!condition)
    {
        throw ContactError(message);
    }
}

std::string identity(const Json& value)
{
    const auto id = value.get<std::string>();
    require(id.size() == 36, "정규 UUID 길이가 필요합니다.");
    for (std::size_t i = 0; i < id.size(); ++i)
    {
        const char c = id[i];
        const bool separator = i == 8 || i == 13 || i == 18 || i == 23;
        require(separator ? c == '-' : ((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f')),
            "정규 UUID 문자가 필요합니다.");
    }
    return id;
}

double number(const Json& value)
{
    require(value.is_number(), "유한한 CAD 좌표가 필요합니다.");
    const double result = value.get<double>();
    require(std::isfinite(result) && std::abs(result) <= 1e6, "CAD 좌표 범위를 초과했습니다.");
    return result;
}

double positive(const Json& value)
{
    const double result = number(value);
    require(result >= MinimumSize, "CAD 치수가 최소값보다 작습니다.");
    return result;
}

gp_Pnt point(const Json& value, double z)
{
    require(value.is_array() && value.size() == 2, "평면 좌표 두 개가 필요합니다.");
    return {number(value.at(0)), number(value.at(1)), z};
}

TopoDS_Edge arc(double radius, const gp_Pnt& center, double start, double sweep)
{
    const gp_Circ circle(gp_Ax2(center, gp_Dir(0., 0., 1.)), radius);
    const double end = start + sweep;
    require(radius >= MinimumSize && sweep != 0. && std::abs(sweep) <= 2. * Pi,
        "원호의 반지름 또는 회전이 지원 범위를 벗어났습니다.");
    TopoDS_Edge edge = BRepBuilderAPI_MakeEdge(circle, std::min(start, end), std::max(start, end)).Edge();
    if (sweep < 0.)
    {
        edge.Reverse();
    }
    return edge;
}

TopoDS_Shape prism(const std::vector<TopoDS_Edge>& edges, double thickness)
{
    BRepBuilderAPI_MakeWire wire;
    for (const auto& edge : edges)
    {
        wire.Add(edge);
    }
    require(wire.IsDone(), "도체 경계를 연결할 수 없습니다.");
    BRepBuilderAPI_MakeFace face(wire.Wire());
    require(face.IsDone(), "기하 경계로부터 면을 만들 수 없습니다.");
    return BRepPrimAPI_MakePrism(face.Face(), gp_Vec(0., 0., thickness)).Shape();
}

TopoDS_Shape cylinder(const gp_Pnt& center, double radius, double thickness)
{
    return BRepPrimAPI_MakeCylinder(gp_Ax2(center, gp_Dir(0., 0., 1.)), radius, thickness).Shape();
}

TopoDS_Shape subtract(const TopoDS_Shape& body, const TopoDS_Shape& hole)
{
    BRepAlgoAPI_Cut cut(body, hole);
    require(cut.IsDone() && !cut.Shape().IsNull(), "CAD 절삭이 실패했습니다.");
    return cut.Shape();
}

TopoDS_Shape line_shape(const Json& shape, double z, double thickness)
{
    const gp_Pnt start = point(shape.at("start_mm"), z);
    const gp_Pnt end = point(shape.at("end_mm"), z);
    const double r = positive(shape.at("width_mm")) * 0.5;
    const double span = start.Distance(end);
    require(span >= MinimumSize, "선 중심선이 최소 길이보다 짧습니다.");
    const double ux = (end.X() - start.X()) / span;
    const double uy = (end.Y() - start.Y()) / span;
    const double angle = std::atan2(uy, ux);
    const gp_Vec offset(-uy * r, ux * r, 0.);
    const gp_Pnt start_left = start.Translated(offset);
    const gp_Pnt start_right = start.Translated(-offset);
    const gp_Pnt end_left = end.Translated(offset);
    const gp_Pnt end_right = end.Translated(-offset);
    return prism({
        BRepBuilderAPI_MakeEdge(start_left, end_left).Edge(),
        arc(r, end, angle + Pi * 0.5, -Pi),
        BRepBuilderAPI_MakeEdge(end_right, start_right).Edge(),
        arc(r, start, angle - Pi * 0.5, -Pi),
    }, thickness);
}

TopoDS_Shape arc_shape(const Json& shape, double z, double thickness)
{
    const gp_Pnt center = point(shape.at("center_mm"), z);
    const double radius = positive(shape.at("radius_mm"));
    const double cap = positive(shape.at("width_mm")) * 0.5;
    const double start = std::remainder(number(shape.at("start_angle_deg")), 360.) * Pi / 180.;
    const double degrees = number(shape.at("sweep_angle_deg"));
    const double inner = radius - cap;
    require(std::abs(degrees) >= 1e-6 && std::abs(degrees) <= 360. && inner >= MinimumSize,
        "원호 안쪽 반지름 또는 회전이 유효하지 않습니다.");
    if (std::abs(degrees) == 360.)
    {
        return subtract(cylinder(center, radius + cap, thickness), cylinder(center, inner, thickness));
    }
    if (std::abs(degrees) > 180.)
    {
        const double gap = 2. * radius * std::sin((360. - std::abs(degrees)) * Pi / 360.);
        require(gap > 2. * cap + MinimumSize, "원호 끝단의 자기 중첩을 지원하지 않습니다.");
    }
    const double sweep = degrees * Pi / 180.;
    const double end = start + sweep;
    const double direction = std::copysign(Pi, sweep);
    const auto cap_center = [center, radius](double angle)
    {
        return gp_Pnt(center.X() + radius * std::cos(angle), center.Y() + radius * std::sin(angle), center.Z());
    };
    return prism({
        arc(radius + cap, center, start, sweep),
        arc(cap, cap_center(end), end, direction),
        arc(inner, center, end, -sweep),
        arc(cap, cap_center(start), start + Pi, direction),
    }, thickness);
}

TopoDS_Shape pad_shape(const Json& input, double z, double thickness)
{
    const auto center = point(input.at("center_mm"), z);
    const auto& size = input.at("size_mm");
    require(size.is_array() && size.size() == 2, "패드의 가로와 세로 치수가 필요합니다.");
    const double width = positive(size[0]);
    const double height = positive(size[1]);
    if (input.at("pad_shape") == "circle")
    {
        require(std::abs(width - height) <= Tolerance, "원형 패드의 두 지름이 다릅니다.");
        return cylinder(center, width * 0.5, thickness);
    }
    require(input.at("pad_shape") == "rectangle", "원형과 사각형 패드를 지원합니다.");
    const double angle = std::remainder(number(input.at("rotation_deg")), 360.) * Pi / 180.;
    const double u = std::cos(angle);
    const double v = std::sin(angle);
    const auto corner = [&](double x, double y)
    {
        return gp_Pnt(center.X() + u * x - v * y, center.Y() + v * x + u * y, z);
    };
    const auto a = corner(-width * .5, -height * .5);
    const auto b = corner(width * .5, -height * .5);
    const auto c = corner(width * .5, height * .5);
    const auto d = corner(-width * .5, height * .5);
    return prism({BRepBuilderAPI_MakeEdge(a, b).Edge(), BRepBuilderAPI_MakeEdge(b, c).Edge(),
        BRepBuilderAPI_MakeEdge(c, d).Edge(), BRepBuilderAPI_MakeEdge(d, a).Edge()}, thickness);
}

double volume(const TopoDS_Shape& shape)
{
    GProp_GProps mass;
    BRepGProp::VolumeProperties(shape, mass);
    return std::abs(mass.Mass());
}

double distance(const TopoDS_Shape& left, const TopoDS_Shape& right)
{
    const BRepExtrema_DistShapeShape distance(left, right);
    require(distance.IsDone(), "비아 접촉 거리를 구할 수 없습니다.");
    return distance.Value();
}

const Body& find_body(const std::vector<Body>& bodies, const std::string& id)
{
    const auto body = std::find_if(bodies.begin(), bodies.end(), [&](const Body& candidate)
    {
        return candidate.id == id;
    });
    require(body != bodies.end(), "비아가 참조한 패드 몸체가 없습니다.");
    return *body;
}

/** @brief 절삭 공구의 원 또는 캡슐 중심과 다각형 꼭짓점이 기판 내부에 있는지 확인한다. */
void require_internal(const Json& board, const gp_Pnt& center, double radius)
{
    const double margin = radius + MinimumSize;
    if (board.value("kind", "") == "circle")
    {
        require(center.Distance(point(board.at("center_mm"), center.Z())) + margin <= positive(board.at("radius_mm")),
            "절삭 경계가 원형 기판을 벗어났습니다.");
        return;
    }
    require(center.X() >= margin && center.Y() >= margin
        && center.X() + margin <= positive(board.at("width_mm"))
        && center.Y() + margin <= positive(board.at("height_mm")), "절삭 경계가 사각형 기판을 벗어났습니다.");
}

TopoDS_Shape cutout_tool(const Json& board, const Json& shape, double bottom, double height, double offset = 0.)
{
    const auto kind = shape.at("kind").get<std::string>();
    if (kind == "circle")
    {
        const auto center = point(shape.at("center_mm"), bottom);
        const double radius = positive(shape.at("diameter_mm")) * .5 + offset;
        require_internal(board, center, radius);
        return cylinder(center, radius, height);
    }
    if (kind == "capsule")
    {
        const auto center = point(shape.at("center_mm"), bottom);
        const double width = positive(shape.at("finished_width_mm"));
        const double half_span = (positive(shape.at("finished_length_mm")) - width) * .5;
        require(2. * half_span >= MinimumSize, "캡슐 절삭의 완성 길이는 폭보다 커야 합니다.");
        const double angle = std::remainder(number(shape.at("rotation_deg")), 360.) * Pi / 180.;
        const gp_Vec delta(std::cos(angle) * half_span, std::sin(angle) * half_span, 0.);
        const auto start = center.Translated(-delta);
        const auto stop = center.Translated(delta);
        require_internal(board, start, width * .5 + offset);
        require_internal(board, stop, width * .5 + offset);
        return line_shape({{"start_mm",{start.X(),start.Y()}},{"end_mm",{stop.X(),stop.Y()}},{"width_mm",width + 2. * offset}},
            bottom, height);
    }
    const auto& outer = shape.at("outer_mm");
    require(kind == "polygon" && outer.is_array() && outer.size() >= 3 && outer.size() <= 64,
        "절삭에 유효한 직선 다각형 외곽이 필요합니다.");
    std::vector<TopoDS_Edge> edges;
    for (std::size_t index = 0; index < outer.size(); ++index)
    {
        const auto start = point(outer[index], bottom);
        const auto stop = point(outer[(index + 1) % outer.size()], bottom);
        require(start.Distance(stop) >= MinimumSize, "절삭 다각형의 모서리가 너무 짧습니다.");
        require_internal(board, start, 0.);
        edges.push_back(BRepBuilderAPI_MakeEdge(start, stop).Edge());
    }
    return prism(edges, height);
}

/**
 * @brief 독립 도금 원형 홀과 슬롯이 양단 패드의 실제 도금 여유를 만족하는지 확인한다.
 */
std::string plated_connections(const Json& opening, const Json& input, double offset, double upper,
    const std::vector<Body>& bodies, std::vector<ViaContact>& connections)
{
    const auto& layers = input.at("layers");
    const auto conductor = [](const Json& layer) { return layer.at("role") == "conductor"; };
    const auto first = std::find_if(layers.begin(), layers.end(), conductor);
    const auto last = std::find_if(layers.rbegin(), layers.rend(), conductor);
    require_contact(first != layers.end() && last != layers.rend() && first->at("id") != last->at("id"),
        "도금 제조 홀에 서로 다른 양단 도체층이 필요합니다.");
    const auto bottom = identity(first->at("id"));
    const auto top = identity(last->at("id"));
    require_contact(std::abs(number(first->at("z_min_mm")) - number(layers.front().at("z_min_mm"))) <= Tolerance
        && std::abs(number(last->at("z_min_mm")) + positive(last->at("thickness_mm")) - upper) <= Tolerance,
        "도금 제조 홀의 두 도체층은 기본 적층의 양 끝이어야 합니다.");
    const auto declared = opening.at("material_ref");
    const auto material = declared.is_null() ? first->at("material_id") : declared;
    const auto id = identity(opening.at("id"));
    const auto& pads = opening.at("pad_ids");
    require_contact(pads.is_array() && pads.size() >= 2 && pads.size() <= 8 && !opening.at("net_id").is_null(),
        "도금 제조 홀의 네트와 패드 참조가 필요합니다.");
    std::unordered_set<std::string> pad_ids;
    std::unordered_set<std::string> pad_layers;
    const auto& shapes = input.at("shapes");
    for (const auto& entry : pads)
    {
        const auto key = identity(entry);
        const auto pad = std::find_if(shapes.begin(), shapes.end(), [&](const Json& row) { return row.at("id") == key; });
        require_contact(pad_ids.insert(key).second && pad != shapes.end() && pad->at("kind") == "pad"
            && pad->at("net_id") == opening.at("net_id"), "도금 제조 홀에 같은 네트의 실제 출력 패드가 필요합니다.");
        const auto id_layer = identity(pad->at("layer_id"));
        const auto layer = std::find_if(layers.begin(), layers.end(), [&](const Json& row) { return row.at("id") == id_layer; });
        require_contact(layer != layers.end(), "도금 제조 홀이 참조한 패드의 층이 없습니다.");
        const auto pad_material = pad->at("material_ref");
        require_contact((pad_material.is_null() ? layer->at("material_id") : pad_material) == material,
            "도금 제조 홀과 패드의 재료 참조가 다릅니다.");
        const auto coverage = cutout_tool(input.at("board"), opening.at("shape"), number(layer->at("z_min_mm")),
            positive(layer->at("thickness_mm")), offset + MinimumSize);
        require_contact(volume(subtract(coverage, find_body(bodies, key).shape)) <= 1e-18,
            "도금 제조 홀의 패드에 양의 접촉 여유가 없습니다.");
        pad_layers.insert(id_layer);
        connections.push_back({id, key});
    }
    require_contact(pad_layers.contains(bottom) && pad_layers.contains(top), "도금 제조 홀의 양단 패드가 필요합니다.");
    return bottom;
}

/** @brief 기본 적층의 실제 유전체와 동박에서 관통 공구의 교집합만 제거한다. */
void apply_openings(const Json& cuts, const Json& input, double top, std::vector<Body>& bodies,
    std::vector<TopoDS_Shape>& tools, std::unordered_set<std::string>& ids, std::vector<ViaContact>& connections)
{
    require(cuts.is_array(), "기판 절삭과 제조 홀은 배열이어야 합니다.");
    if (cuts.empty())
    {
        return;
    }
    const auto& board = input.at("board");
    const auto& layers = input.at("layers");
    std::map<std::string, double> dielectric_heights;
    for (const auto& layer : layers)
    {
        if (layer.at("role") == "dielectric")
        {
            dielectric_heights.emplace(identity(layer.at("id")), positive(layer.at("thickness_mm")));
        }
    }
    require(!dielectric_heights.empty(), "관통 절삭에는 유전체 적층이 필요합니다.");
    const double bottom = number(layers.front().at("z_min_mm")) - 1.;
    const double height = top - bottom + 1.;
    const auto board_id = identity(board.at("id"));
    for (const auto& cut : cuts)
    {
        const auto id = identity(cut.at("id"));
        require(id != board_id && ids.insert(id).second, "절삭 원본 식별자가 중복되었습니다.");
        const bool plated = cut.value("plating", "") == "plated";
        const double offset = plated ? positive(cut.at("plating_thickness_mm")) : 0.;
        const auto& shape = cut.at("shape");
        const auto tool = cutout_tool(board, shape, bottom, height, offset);
        const double area = volume(tool) / height;
        require(BRepCheck_Analyzer(tool).IsValid() && area > 1e-12, "절삭 공구 공차 또는 위상이 유효하지 않습니다.");
        for (const auto& previous : tools)
        {
            require(distance(previous, tool) > Tolerance, "절삭 또는 비아 공구가 겹칩니다.");
        }
        tools.push_back(tool);
        std::string anchor;
        TopoDS_Shape barrel;
        if (plated)
        {
            anchor = plated_connections(cut, input, offset, top, bodies, connections);
            const double lower = number(layers.front().at("z_min_mm"));
            const double span = top - lower;
            const auto outer = cutout_tool(board, shape, lower, span, offset);
            const auto inner = cutout_tool(board, shape, lower, span);
            const double expected = volume(outer) - volume(inner);
            barrel = subtract(outer, inner);
            require(expected > 1e-18 && std::abs(volume(barrel) - expected) <= expected * 1e-7
                && BRepCheck_Analyzer(barrel).IsValid(), "제조 홀 도금 배럴의 위상 또는 부피가 다릅니다.");
        }
        for (auto& body : bodies)
        {
            double expected = 0.;
            if (body.role == "dielectric")
            {
                expected = area * dielectric_heights.at(body.layer);
            }
            else
            {
                if (distance(body.shape, tool) > Tolerance)
                {
                    continue;
                }
                BRepAlgoAPI_Common common(body.shape, tool);
                require(common.IsDone() && BRepCheck_Analyzer(common.Shape()).IsValid(), "동박과 관통 공구의 교집합을 확인할 수 없습니다.");
                expected = volume(common.Shape());
                if (expected <= 1e-18)
                {
                    continue;
                }
            }
            const double before = volume(body.shape);
            auto result = subtract(body.shape, tool);
            const double remaining = volume(result);
            require(std::abs(before - remaining - expected) <= std::max(1e-10, expected * 1e-7),
                "관통 공구와 재료의 겹친 체적만큼 절삭되지 않았습니다.");
            require(remaining > 1e-18 && TopExp_Explorer(result, TopAbs_SOLID).More()
                && BRepCheck_Analyzer(result).IsValid(), "관통 가공 뒤 유효한 원래 재료가 남아야 합니다.");
            body.shape = std::move(result);
            body.sources.push_back(id);
            std::sort(body.sources.begin(), body.sources.end());
        }
        if (plated)
        {
            bodies.push_back({id, anchor, "conductor", {id}, barrel});
        }
    }
}

TopoDS_Shape board_solid(const Json& board, double z, double height)
{
    if (board.value("kind", "") == "circle")
    {
        return cylinder(point(board.at("center_mm"), z), positive(board.at("radius_mm")), height);
    }
    require(!board.contains("kind") || board.at("kind") == "rectangle", "지원하지 않는 기판 외곽입니다.");
    return BRepPrimAPI_MakeBox(gp_Pnt(0., 0., z), positive(board.at("width_mm")), positive(board.at("height_mm")), height).Shape();
}

TopoDS_Shape surface_rectangle(const Json& spec, double z, double height)
{
    require(spec.is_array() && spec.size() == 4, "표면층의 사각 피복과 개구에 X, Y, 폭, 길이가 필요합니다.");
    return BRepPrimAPI_MakeBox(gp_Pnt(number(spec[0]), number(spec[1]), z), positive(spec[2]), positive(spec[3]), height).Shape();
}

/**
 * @brief 기판 외면의 실제 피복을 만들고 지정한 가공 공구만 통과시킨다.
 */
void apply_surfaces(const Json& input, const Json& mechanical, std::vector<Body>& bodies, std::unordered_set<std::string>& ids)
{
    constexpr double volume_tolerance = Tolerance * Tolerance * Tolerance;
    const auto surfaces = input.value("surface_layers", Json::array());
    require(surfaces.is_array() && surfaces.size() <= 16, "물리 표면층 목록의 상한을 넘었습니다.");
    const auto& board = input.at("board");
    for (const auto& row : surfaces)
    {
        const auto id = identity(row.at("id"));
        require(id != identity(board.at("id")) && ids.insert(id).second, "표면층의 원본 ID가 중복되었습니다.");
        const double lower = number(row.at("z_min_mm"));
        const double height = positive(row.at("thickness_mm"));
        require(std::abs(lower + height) <= 1e6 && lower + height > lower, "표면층의 실제 Z 범위가 CAD 범위를 벗어났습니다.");
        const auto outline = board_solid(board, lower, height);
        auto shape = outline;
        if (!row.at("rectangle_mm").is_null())
        {
            shape = surface_rectangle(row.at("rectangle_mm"), lower, height);
            require(volume(subtract(shape, outline)) <= volume_tolerance, "사각 표면 피복이 기판 외곽을 벗어났습니다.");
        }
        const auto& openings = row.at("openings_mm");
        require(openings.is_array() && openings.size() <= 8, "표면층 사각 개구의 상한을 초과했습니다.");
        for (const auto& item : openings)
        {
            const auto opening = surface_rectangle(item, lower, height);
            require(volume(subtract(opening, shape)) <= std::max(volume_tolerance, volume(opening) * 1e-10),
                "사각 개구가 표면 재료를 벗어나거나 앞선 개구와 겹칩니다.");
            shape = subtract(shape, opening);
        }
        std::vector sources{id};
        for (const auto& cut : mechanical)
        {
            const auto targets = cut.value("surface_cut_ids", Json::array());
            if (std::find(targets.begin(), targets.end(), id) == targets.end())
            {
                continue;
            }
            const auto cutter = cutout_tool(board, cut.at("shape"), lower, height);
            BRepAlgoAPI_Common overlap(shape, cutter);
            require(overlap.IsDone() && volume(overlap.Shape()) > volume_tolerance,
                "지정한 물리 표면의 가공이 실제 재료와 만나야 합니다.");
            shape = subtract(shape, cutter);
            sources.push_back(identity(cut.at("id")));
        }
        require(TopExp_Explorer(shape, TopAbs_SOLID).More() && BRepCheck_Analyzer(shape).IsValid(),
            "물리 표면 가공 뒤 유효한 피복 고체가 남아야 합니다.");
        for (const auto& body : bodies)
        {
            if (distance(shape, body.shape) > Tolerance)
            {
                continue;
            }
            BRepAlgoAPI_Common overlap(shape, body.shape);
            require(overlap.IsDone() && volume(overlap.Shape()) <= volume_tolerance,
                "물리 표면층이 다른 고체의 부피와 겹칩니다.");
        }
        std::sort(sources.begin(), sources.end());
        bodies.push_back({id, id, "surface", std::move(sources), shape});
    }
}

/** @brief 단일과 혼합 길이 단위의 검토 결과를 동일한 공개 필드로 구성한다. */
Json step_length_source(const StoredStep& imported)
{
    Json result{{"source_length_unit", imported.unit}, {"source_to_mm", nullptr}};
    if (imported.to_mm)
    {
        result["source_to_mm"] = *imported.to_mm;
    }
    else
    {
        result["source_units_to_mm"] = {{"mm", 1.}, {"inch", 25.4}};
    }
    return result;
}

/** @brief 설치 물체를 원점 기준으로 회전하고 저장된 기판 좌표에 놓는다. */
void place_environment(const Json& parts, const fs::path& stage, std::vector<Body>& bodies, std::unordered_set<std::string>& ids)
{
    require(parts.is_array() && parts.size() <= 16, "외부 설치 물체 수가 상한을 초과했습니다.");
    for (const auto& part : parts)
    {
        const auto id = identity(part.at("id"));
        require(ids.insert(id).second, "외부 설치 물체의 원본 ID가 중복되었습니다.");
        const auto kind = part.at("kind");
        TopoDS_Shape shape;
        Json stored;
        std::optional<StoredStep> assembly;
        if (kind == "step")
        {
            const auto path = stage / "external" / (id + ".step");
            const auto& reference = part.at("source_step");
            require(fs::file_size(path) == reference.at("bytes").get<std::size_t>(), "외부 STEP 원본의 작업 바이트 수가 다릅니다.");
            auto imported = read_stored_step(path);
            shape = imported.shape;
            stored = {{"id", id}, {"sha256", reference.at("sha256")}, {"bytes", reference.at("bytes")}};
            stored.update(step_length_source(imported));
            if (!imported.assembly.IsNull())
            {
                assembly = std::move(imported);
            }
        }
        else
        {
            require(kind == "box" || kind == "isolated_pec_box" || kind == "grounded_pec_box" || kind == "dielectric_case",
                "지원하지 않는 외부 설치 물체입니다.");
            const auto& size = part.at("size_mm");
            require(size.is_array() && size.size() == 3, "외부 설치 물체의 세 축 치수가 필요합니다.");
            const double width = positive(size[0]);
            const double length = positive(size[1]);
            const double height = positive(size[2]);
            shape = BRepPrimAPI_MakeBox(width, length, height).Shape();
            if (kind == "dielectric_case")
            {
                const double wall = positive(part.at("wall_mm"));
                require(std::min(width, length) > 2. * wall && height > wall, "케이스 안쪽에 양의 빈 공간이 필요합니다.");
                const auto cavity = BRepPrimAPI_MakeBox(gp_Pnt(wall, wall, 0.), width - 2. * wall, length - 2. * wall, height - wall).Shape();
                shape = subtract(shape, cavity);
            }
        }
        const auto& position = part.at("translation_mm");
        require(position.is_array() && position.size() == 3, "외부 설치 물체의 X, Y, Z 좌표가 필요합니다.");
        const double yaw = number(part.at("yaw_deg"));
        require(std::abs(yaw) <= 360., "외부 설치 물체의 Z축 회전 범위가 다릅니다.");
        gp_Trsf transform;
        transform.SetRotation(gp_Ax1(gp_Pnt(0., 0., 0.), gp_Dir(0., 0., 1.)), yaw * Pi / 180.);
        transform.SetTranslationPart(gp_Vec(number(position[0]), number(position[1]), number(position[2])));
        const TopLoc_Location origin(transform);
        const auto edits = part.find("instance_offsets");
        const auto replacements = part.find("instance_replacements");
        if ((edits != part.end() && !edits->empty()) || (replacements != part.end() && !replacements->empty()))
        {
            require(assembly.has_value(), "말단 배치에는 외부 STEP 조립 정보가 필요합니다.");
            assembly = edit_stored_tree(*assembly, part, origin, stage);
            shape = assembly->shape;
            if (edits != part.end() && !edits->empty())
            {
                stored["instance_offsets"] = *edits;
            }
            if (replacements != part.end() && !replacements->empty())
            {
                stored["instance_replacements"] = *replacements;
                stored["replacement_sources"] = part.at("replacement_sources");
            }
        }
        BRepBuilderAPI_Transform placed(shape, transform, false);
        require(placed.IsDone() && BRepCheck_Analyzer(placed.Shape()).IsValid(), "배치한 외부 설치 물체의 위상이 유효하지 않습니다.");
        shape = placed.Shape();
        Bnd_Box box;
        BRepBndLib::AddOptimal(shape, box, false, false);
        for (const auto& point : {box.CornerMin(), box.CornerMax()})
        {
            require(std::max({std::abs(point.X()), std::abs(point.Y()), std::abs(point.Z())}) <= 1e6,
                "외부 설치 물체의 배치 경계가 CAD 좌표 범위를 벗어났습니다.");
        }
        bodies.push_back({id, id, "environment", {id}, shape, stored, std::move(assembly), origin});
    }
}

/**
 * @brief 별도 형상 간 실제 간격과 증거점을 기록하고 부피가 겹치는 배치를 거절한다.
 */
Json environment_review(const Json& parts, const std::map<std::string, TopoDS_Shape>& shapes)
{
    Json report = Json::array();
    for (const auto& part : parts)
    {
        const auto id = identity(part.at("id"));
        const auto& origin = shapes.at(id);
        std::string nearby;
        double closest = std::numeric_limits<double>::infinity();
        Json points;
        for (const auto& [other,shape] : shapes)
        {
            if (id == other)
            {
                continue;
            }
            BRepExtrema_DistShapeShape gauge(origin, shape);
            require(gauge.IsDone() && gauge.NbSolution() > 0, "외부 물체의 실제 간격과 증거점을 계산할 수 없습니다.");
            const double gap = gauge.Value();
            if (gap <= Tolerance)
            {
                BRepAlgoAPI_Common overlap(origin, shape);
                require(overlap.IsDone(), "외부 물체의 교차를 계산할 수 없습니다.");
                require_contact(volume(overlap.Shape()) <= Tolerance * Tolerance * Tolerance, "외부 설치 물체가 다른 고체의 부피와 겹칩니다.");
            }
            if (gap < closest)
            {
                nearby = other;
                closest = gap;
                const auto first = gauge.PointOnShape1(1);
                const auto second = gauge.PointOnShape2(1);
                points = {{first.X(), first.Y(), first.Z()}, {second.X(), second.Y(), second.Z()}};
            }
        }
        require(!nearby.empty(), "외부 물체의 간격을 대조할 기판 고체가 필요합니다.");
        report.push_back({{"id", id}, {"nearest_id", nearby}, {"clearance_mm", closest}, {"witness_points_mm", points},
            {"relation", closest <= Tolerance ? "touching" : "separated"}, {"electrical_connection", "not_evaluated"},
            {"material_id", part.at("material_id")}});
    }
    return report;
}

std::vector<Body> build(const Json& input, const fs::path& stage, std::vector<ViaContact>& connections)
{
    require(input.at("schema") == "rfad.cad-input/0.1" && input.at("profile") == "rfad.step.mechanical/0.1"
        && input.at("unit") == "mm" && input.at("angle_unit") == "deg" && input.at("tolerance_mm") == Tolerance,
        "CAD 입력 계약 또는 단위가 다릅니다.");
    const auto& transform = input.at("transform");
    const Json identity_rotation = {{1., 0., 0.}, {0., 1., 0.}, {0., 0., 1.}};
    require(transform.at("rotation") == identity_rotation && transform.at("translation_mm") == Json::array({0., 0., 0.}),
        "현재 작업자는 평행 이동과 회전이 없는 기판 좌표계를 지원합니다.");
    const auto mechanical = input.value("mechanical", Json::object());
    require(mechanical.is_object(), "기판 기계 입력은 객체여야 합니다.");
    for (auto item = mechanical.begin(); item != mechanical.end(); ++item)
    {
        require(item.key() == "cutouts" || item.key() == "holes", "지원하지 않는 기판 기계 입력이 있습니다.");
    }
    auto openings = mechanical.value("cutouts", Json::array());
    const auto holes = mechanical.value("holes", Json::array());
    require(openings.is_array() && openings.size() <= 16 && holes.is_array() && holes.size() <= 64,
        "기판 절삭과 제조 홀 목록이 유효하지 않습니다.");
    for (const auto& hole : holes)
    {
        require((hole.at("plating") == "unplated" || hole.at("plating") == "plated")
            && (hole.at("shape").at("kind") == "circle" || hole.at("shape").at("kind") == "capsule"),
            "도금 상태를 지정한 관통 원형 홀과 직선 슬롯을 지원합니다.");
        openings.push_back(hole);
    }
    const auto& layers = input.at("layers");
    const auto& shapes = input.at("shapes");
    require(layers.is_array() && !layers.empty() && layers.size() <= 32,
        "유효한 적층 목록이 필요합니다.");
    require(shapes.is_array() && shapes.size() <= 256, "도체 목록이 상한을 넘었습니다.");
    const auto& board = input.at("board");
    const auto board_id = identity(board.at("id"));
    std::map<std::string, std::array<double, 2>> conductive;
    std::vector<std::string> conductor_order;
    std::map<std::string, Json> conductor_materials;
    std::map<std::string, const Json*> projected;
    std::vector<Body> bodies;
    std::unordered_set<std::string> body_ids;
    double last_top = -1e6;
    for (const auto& layer : layers)
    {
        const auto id = identity(layer.at("id"));
        const auto role = layer.at("role").get<std::string>();
        const double z = number(layer.at("z_min_mm"));
        const double height = positive(layer.at("thickness_mm"));
        require(z + Tolerance >= last_top && z + height <= 1e6, "CAD 적층이 겹치거나 범위를 넘었습니다.");
        last_top = z + height;
        if (role == "conductor")
        {
            require(conductive.emplace(id, std::array{z, height}).second, "도체 층 ID가 중복되었습니다.");
            conductor_order.push_back(id);
            conductor_materials.emplace(id, layer.value("material_id", Json(nullptr)));
            continue;
        }
        require(role == "dielectric" && body_ids.insert(id).second, "유전체 층 ID 또는 역할이 유효하지 않습니다.");
        const auto shape = board_solid(board, z, height);
        std::vector sources {board_id, id};
        std::sort(sources.begin(), sources.end());
        bodies.push_back({id, id, role, std::move(sources), shape});
    }
    for (const auto& source : shapes)
    {
        const auto id = identity(source.at("id"));
        const auto layer = identity(source.at("layer_id"));
        require(body_ids.insert(id).second && conductive.contains(layer), "도체 ID 또는 층이 유효하지 않습니다.");
        projected.emplace(id, &source);
        const auto [z, height] = conductive.at(layer);
        const auto kind = source.at("kind").get<std::string>();
        if (kind == "via")
        {
            continue;
        }
        require(kind == "line_path" || kind == "arc_path" || kind == "pad", "지원하지 않는 CAD 도체입니다.");
        const auto shape = kind == "line_path" ? line_shape(source, z, height)
            : kind == "arc_path" ? arc_shape(source, z, height) : pad_shape(source, z, height);
        bodies.push_back({id, layer, "conductor", {id}, shape});
    }
    std::vector<TopoDS_Shape> drill_shapes;
    for (const auto& source : shapes)
    {
        if (source.at("kind") != "via")
        {
            continue;
        }
        require(conductor_order.size() >= 2 && source.at("fill") == "none"
            && !source.at("net_id").is_null(), "관통 비아의 층 또는 도금 접속 조건이 다릅니다.");
        const auto& bottom = conductor_order.front();
        const auto& top = conductor_order.back();
        const auto start = identity(source.at("layer_id"));
        const auto end = identity(source.at("end_layer_id"));
        require((start == bottom && end == top) || (start == top && end == bottom),
            "최하·최상 도체 사이의 관통 비아만 지원합니다.");
        const double low = conductive.at(bottom)[0];
        const auto upper = conductive.at(top);
        const double span = upper[0] + upper[1] - low;
        require(std::abs(low - number(layers.front().at("z_min_mm"))) <= Tolerance
            && std::abs(low + span - last_top) <= Tolerance, "비아의 양 끝을 벗어나는 적층이 있습니다.");
        const auto center = point(source.at("center_mm"), low);
        const double inner = positive(source.at("finished_hole_diameter_mm")) * .5;
        const double outer = inner + positive(source.at("plating_thickness_mm"));
        if (!source.at("tool_hole_diameter_mm").is_null())
        {
            require(std::abs(positive(source.at("tool_hole_diameter_mm")) - 2. * outer) <= Tolerance,
                "공구 지름과 완성 지름 및 도금 두께가 일치하지 않습니다.");
        }
        const double margin = outer + MinimumSize;
        if (board.value("kind", "") == "circle")
        {
            require(center.Distance(point(board.at("center_mm"), low)) + margin <= positive(board.at("radius_mm")),
                "비아가 원형 기판 경계를 벗어났습니다.");
        }
        else
        {
            require(center.X() >= margin && center.Y() >= margin
                && center.X() + margin <= positive(board.at("width_mm"))
                && center.Y() + margin <= positive(board.at("height_mm")), "비아가 기판 경계를 벗어났습니다.");
        }
        const auto drill = cylinder(center, outer, span);
        for (const auto& previous : drill_shapes)
        {
            require(distance(previous, drill) > Tolerance, "비아 공구 구멍이 겹칩니다.");
        }
        drill_shapes.push_back(drill);
        const auto barrel = subtract(drill, cylinder(center, inner, span));
        const double expected = Pi * (outer * outer - inner * inner) * span;
        require(std::abs(volume(barrel) - expected) <= expected * 1e-7, "비아 도금 부피가 중공 원통과 다릅니다.");
        const auto id = identity(source.at("id"));
        const auto& pads = source.at("pad_ids");
        require(pads.is_array() && pads.size() >= 2 && pads.size() <= 8, "비아에 고유한 양단 패드가 필요합니다.");
        std::unordered_set<std::string> pad_ids;
        std::unordered_set<std::string> pad_layers;
        const auto material = [&](const Json& shape, const std::string& layer)
        {
            const auto requested = shape.value("material_ref", Json(nullptr));
            return requested.is_null() ? conductor_materials.at(layer) : requested;
        };
        require(!material(source, start).is_null(), "비아 접속 확인에는 명시한 도금 재료가 필요합니다.");
        for (const auto& pad : pads)
        {
            const auto key = identity(pad);
            require(pad_ids.insert(key).second && projected.contains(key), "비아 패드 ID가 중복되거나 존재하지 않습니다.");
            const auto& spec = *projected.at(key);
            const auto layer = identity(spec.at("layer_id"));
            require(spec.at("kind") == "pad" && spec.at("net_id") == source.at("net_id")
                && material(spec, layer) == material(source, start), "비아와 패드의 net 또는 재료가 다릅니다.");
            const auto [z, height] = conductive.at(layer);
            auto plane = center;
            plane.SetZ(z);
            const auto coverage = cylinder(plane, margin, height);
            require(volume(subtract(coverage, find_body(bodies, key).shape)) <= 1e-18,
                "비아 패드에 양의 annular 여유가 없습니다.");
            pad_layers.insert(layer);
            connections.push_back({id, key});
        }
        require(pad_layers.contains(bottom) && pad_layers.contains(top), "관통 비아 양단의 패드가 필요합니다.");
        for (auto& body : bodies)
        {
            BRepAlgoAPI_Common common(body.shape, drill);
            require(common.IsDone(), "비아 절삭 영역을 계산할 수 없습니다.");
            if (volume(common.Shape()) > 1e-18)
            {
                body.shape = subtract(body.shape, drill);
                body.sources.push_back(id);
                std::sort(body.sources.begin(), body.sources.end());
            }
        }
        bodies.push_back({id, start, "conductor", {id}, barrel});
    }
    apply_openings(openings, input, last_top, bodies, drill_shapes, body_ids, connections);
    apply_surfaces(input, openings, bodies, body_ids);
    place_environment(input.value("environment_parts", Json::array()), stage, bodies, body_ids);
    for (const auto& contact : connections)
    {
        require_contact(distance(find_body(bodies, contact.barrel).shape, find_body(bodies, contact.pad).shape) <= Tolerance,
            "절삭 뒤 도금 배럴과 패드가 접촉하지 않습니다.");
    }
    require(!bodies.empty() && bodies.size() <= 256, "출력 CAD 몸체 수가 유효하지 않습니다.");
    return bodies;
}

struct Measure
{
    std::array<double, 6> bounds;
    gp_Pnt center;
    double volume;
    std::size_t solids;
};

Measure measure(const TopoDS_Shape& shape)
{
    Bnd_Box box;
    BRepBndLib::AddOptimal(shape, box, false, false);
    Measure result{};
    box.Get(result.bounds[0], result.bounds[1], result.bounds[2], result.bounds[3], result.bounds[4], result.bounds[5]);
    GProp_GProps mass;
    BRepGProp::VolumeProperties(shape, mass);
    result.volume = std::abs(mass.Mass());
    result.center = mass.CentreOfMass();
    for (TopExp_Explorer explorer(shape, TopAbs_SOLID); explorer.More(); explorer.Next())
    {
        ++result.solids;
    }
    return result;
}

/** @brief 사용자가 보낸 한 STEP 원본의 형상과 기준면을 읽기 전용으로 검토한다. */
void inspect_step(const fs::path& source, const fs::path& output)
{
    const auto step = read_stored_step(source);
    const auto info = measure(step.shape);
    for (const auto boundary : info.bounds)
    {
        require(std::isfinite(boundary) && std::abs(boundary) <= 1e6, "외부 STEP의 형상 경계가 CAD 좌표 범위를 벗어났습니다.");
    }
    const std::array<double, 3> center{info.center.X(), info.center.Y(), info.center.Z()};
    require(std::isfinite(info.volume) && info.volume > 0.
        && std::all_of(center.begin(), center.end(), [](double coordinate) {return std::isfinite(coordinate);}),
        "외부 STEP의 부피 또는 중심이 유효하지 않습니다.");
    std::size_t faces = 0;
    for (TopExp_Explorer face(step.shape, TopAbs_FACE); face.More(); face.Next())
    {
        ++faces;
    }
    auto report = stored_step_datums(step);
    report.update(step_length_source(step));
    report.update({{"unit", "mm"},
        {"shape", step.assembly.IsNull() ? "single_solid" : "assembly"}, {"faces", faces}, {"material_id", nullptr},
        {"bbox_mm", info.bounds}, {"solid_count", info.solids}, {"volume_mm3", info.volume}, {"center_mm", center},
        {"valid_brep", true}, {"thickness_mm", info.bounds[5] - info.bounds[2]}});
    std::ofstream stream(output, std::ios::binary);
    stream << report.dump();
    stream.close();
    require(stream.good(), "외부 STEP 미리보기 결과를 저장할 수 없습니다.");
}

std::string label_name(const TDF_Label& label)
{
    Handle(TDataStd_Name) name;
    require(label.FindAttribute(TDataStd_Name::GetID(), name), "STEP 몸체 이름이 없습니다.");
    const auto& text = name->Get();
    std::vector<char> buffer(static_cast<std::size_t>(text.LengthOfCString()) + 1);
    char* target = buffer.data();
    text.ToUTF8CString(target);
    return buffer.data();
}

/**
 * @brief 봉인 원본과 재수신 몸체의 경계, 솔리드 수 및 부피를 비교한다.
 */
std::array<double, 2> compare_measure(const Measure& source, const Measure& target)
{
    double error = 0.;
    for (std::size_t index = 0; index < source.bounds.size(); ++index)
    {
        error = std::max(error, std::abs(source.bounds[index] - target.bounds[index]));
    }
    const double deviation = std::abs(source.volume - target.volume);
    require(source.solids > 0 && source.solids == target.solids && error <= Tolerance
            && deviation <= std::max(Tolerance * Tolerance * Tolerance, source.volume * 1e-7),
        "재수신 형상의 치수, 고체 수 또는 부피가 허용오차를 벗어났습니다.");
    return {error, deviation};
}

struct Section
{
    double area;
    std::size_t caps;
    std::size_t holes;
};

/**
 * @brief 일정 두께 고체의 상부 평면에서 단면 면적과 관통 경계를 읽는다.
 */
Section section(const TopoDS_Shape& shape)
{
    Section result{};
    for (TopExp_Explorer faces(shape, TopAbs_FACE); faces.More(); faces.Next())
    {
        const auto face = TopoDS::Face(faces.Current());
        const BRepAdaptor_Surface surface(face);
        if (surface.GetType() != GeomAbs_Plane)
        {
            continue;
        }
        const double z = surface.Plane().Axis().Direction().Z();
        const double normal = face.Orientation() == TopAbs_REVERSED ? -z : z;
        if (normal <= 0.999999)
        {
            continue;
        }
        GProp_GProps area;
        BRepGProp::SurfaceProperties(face, area);
        ++result.caps;
        result.area += area.Mass();
        std::size_t wires = 0;
        for (TopExp_Explorer loops(face, TopAbs_WIRE); loops.More(); loops.Next())
        {
            ++wires;
        }
        require(wires > 0, "상부 단면의 외곽 경계가 필요합니다.");
        result.holes += wires - 1;
    }
    require(result.caps > 0 && std::isfinite(result.area) && result.area > 0., "상부 평면 단면을 측정할 수 없습니다.");
    return result;
}

Json compare_section(const TopoDS_Shape& before, const TopoDS_Shape& after, const Measure& source, const Measure& target)
{
    const auto left = section(before);
    const auto right = section(after);
    const double area_error = std::abs(left.area - right.area);
    const double area_tolerance = std::max(Tolerance * Tolerance, left.area * 1e-7);
    const double center_error = std::max({std::abs(source.center.X() - target.center.X()),
        std::abs(source.center.Y() - target.center.Y()), std::abs(source.center.Z() - target.center.Z())});
    const double thickness_error = std::abs((source.bounds[5] - source.bounds[2]) - (target.bounds[5] - target.bounds[2]));
    require(left.caps == right.caps && left.holes == right.holes, "STEP 재수신의 단면 경계 또는 관통 구멍 수가 다릅니다.");
    require(area_error <= area_tolerance && center_error <= Tolerance && thickness_error <= Tolerance,
        "STEP 재수신의 단면적, 중심 또는 두께가 허용오차를 벗어났습니다.");
    return {{"section_loop_count", right.caps + right.holes}, {"through_hole_count", right.holes},
        {"section_area_error_mm2", area_error}, {"section_area_tolerance_mm2", area_tolerance},
        {"center_error_mm", center_error}, {"thickness_error_mm", thickness_error}};
}

void export_step(const std::vector<Body>& bodies, const fs::path& path)
{
    auto application = XCAFApp_Application::GetApplication();
    Handle(TDocStd_Document) document;
    application->NewDocument("MDTV-XCAF", document);
    auto shapes = XCAFDoc_DocumentTool::ShapeTool(document->Main());
    TDF_LabelSequence stored_roots;
    for (const auto& body : bodies)
    {
        require(!body.shape.IsNull() && BRepCheck_Analyzer(body.shape).IsValid(), "OCCT가 유효하지 않은 B-rep를 생성했습니다.");
        if (body.assembly)
        {
            stored_roots.Append(place_stored_tree(*body.assembly, body.stored_placement, document, body.id));
        }
        else
        {
            const auto label = shapes->AddShape(body.shape, false);
            TDataStd_Name::Set(label, TCollection_ExtendedString(body.id.c_str(), true));
        }
    }
    STEPControl_Controller::Init();
    require(Interface_Static::SetCVal("write.step.schema", "AP242DIS"), "AP242 변환을 설정할 수 없습니다.");
    require(Interface_Static::SetCVal("write.step.unit", "MM"), "STEP의 mm 단위를 설정할 수 없습니다.");
    STEPCAFControl_Writer writer;
    writer.SetNameMode(true);
    require(writer.Transfer(document, STEPControl_AsIs), "AP242 STEP 전달이 실패했습니다.");
    if (!stored_roots.IsEmpty())
    {
        export_stored_tree_names(writer, stored_roots);
    }
    std::ofstream file(path, std::ios::binary);
    require(file.good() && writer.WriteStream(file) == IFSelect_RetDone, "STEP 저장이 실패했습니다.");
    file.close();
    require(file.good(), "STEP 파일 닫기가 실패했습니다.");
}

/**
 * @brief STEP 파일을 읽고 원본 몸체 ID와 관통 비아의 패드 접촉을 대조한다.
 */
Json read_step(const std::vector<Body>& bodies, const std::vector<ViaContact>& connections, const Json& parts, const fs::path& path,
    bool check_section = false)
{
    std::map<std::string, const Body*> expected;
    for (const auto& body : bodies)
    {
        expected.emplace(body.id, &body);
    }
    std::ifstream stream(path, std::ios::binary);
    require(stream.good(), "재수신할 STEP 파일을 열 수 없습니다.");
    auto application = XCAFApp_Application::GetApplication();
    STEPCAFControl_Reader reader;
    reader.SetNameMode(true);
    require(reader.ReadStream("TraceWave STEP", stream) == IFSelect_RetDone, "STEP 재수신이 실패했습니다.");
    Handle(TDocStd_Document) restored;
    application->NewDocument("MDTV-XCAF", restored);
    require(reader.Transfer(restored), "STEP 재수신 B-rep 구성이 실패했습니다.");
    TDF_LabelSequence labels;
    const auto restored_tool = XCAFDoc_DocumentTool::ShapeTool(restored->Main());
    if (std::any_of(bodies.begin(), bodies.end(), [](const Body& body) {return body.assembly.has_value();}))
    {
        import_stored_tree_names(reader, restored_tool);
    }
    restored_tool->GetFreeShapes(labels);
    require(static_cast<std::size_t>(labels.Length()) == expected.size(), "STEP 몸체 수가 달라졌습니다.");
    Json verified = Json::array();
    std::map<std::string, Json> trees;
    std::map<std::string, TopoDS_Shape> restored_shapes;
    for (int i = 1; i <= labels.Length(); ++i)
    {
        const auto label = labels.Value(i);
        const auto name = label_name(label);
        require(expected.contains(name), "STEP 재수신 몸체 ID가 다릅니다.");
        const auto& expected_body = *expected.extract(name).mapped();
        const auto source = measure(expected_body.shape);
        const auto restored_body = XCAFDoc_ShapeTool::GetShape(label);
        require(!restored_body.IsNull() && BRepCheck_Analyzer(restored_body).IsValid(), "STEP으로 읽은 B-rep 위상이 유효하지 않습니다.");
        restored_shapes.emplace(name, restored_body);
        const auto target = measure(restored_body);
        if (expected_body.assembly)
        {
            trees.emplace(name, check_stored_tree(*expected_body.assembly, expected_body.stored_placement, label, name));
        }
        const auto [error, deviation] = compare_measure(source, target);
        Json measured{{"id", name}, {"solid_count", target.solids}, {"volume_mm3", target.volume},
            {"max_bounds_error_mm", error}, {"volume_error_mm3", deviation}};
        if (check_section && expected_body.role != "environment")
        {
            measured.update(compare_section(expected_body.shape, restored_body, source, target));
        }
        verified.push_back(std::move(measured));
    }
    Json contacts = Json::array();
    for (const auto& contact : connections)
    {
        const double gap = distance(restored_shapes.at(contact.barrel), restored_shapes.at(contact.pad));
        require(gap <= Tolerance, "STEP 재수신 뒤 비아와 패드가 접촉하지 않습니다.");
        contacts.push_back({{"barrel",contact.barrel},{"pad",contact.pad},{"distance_mm",gap}});
    }
    Json result{{"bodies", std::move(verified)}, {"via_contacts", std::move(contacts)}};
    if (!parts.empty())
    {
        result["environment_placement"] = environment_review(parts, restored_shapes);
    }
    Json sources = Json::array();
    for (const auto& body : bodies)
    {
        if (body.stored_step.is_object())
        {
            auto source = body.stored_step;
            if (const auto tree = trees.find(body.id); tree != trees.end())
            {
                source["hierarchy_in_step"] = true;
                source["assembly"] = tree->second;
            }
            sources.push_back(std::move(source));
        }
    }
    if (!sources.empty())
    {
        result["environment_sources"] = std::move(sources);
    }
    return result;
}

Json mesh_body(const Body& body, std::size_t& triangle_count)
{
    BRepMesh_IncrementalMesh triangulator(body.shape, LinearDeflection, false, AngularDeflection);
    require(triangulator.IsDone(), "OCCT 표시 삼각형을 구성할 수 없습니다.");
    Json vertices = Json::array();
    Json faces = Json::array();
    for (TopExp_Explorer explorer(body.shape, TopAbs_FACE); explorer.More(); explorer.Next())
    {
        const auto face = TopoDS::Face(explorer.Current());
        TopLoc_Location location;
        const auto triangulation = BRep_Tool::Triangulation(face, location);
        require(!triangulation.IsNull(), "OCCT 면에 표시 삼각형이 없습니다.");
        const auto offset = vertices.size();
        for (int i = 1; i <= triangulation->NbNodes(); ++i)
        {
            const auto vertex = triangulation->Node(i).Transformed(location.Transformation());
            vertices.push_back({vertex.X(), vertex.Y(), vertex.Z()});
        }
        for (int i = 1; i <= triangulation->NbTriangles(); ++i)
        {
            int a, b, c;
            triangulation->Triangle(i).Get(a, b, c);
            const gp_Vec u(triangulation->Node(a), triangulation->Node(b));
            const gp_Vec v(triangulation->Node(a), triangulation->Node(c));
            if (u.Crossed(v).SquareMagnitude() == 0.0)
            {
                continue;
            }
            if (face.Orientation() == TopAbs_REVERSED)
            {
                std::swap(b, c);
            }
            faces.push_back({offset + a - 1, offset + b - 1, offset + c - 1});
            ++triangle_count;
            require(triangle_count <= 100000, "CAD 표시 삼각형 수의 상한을 초과했습니다.");
        }
    }
    return {{"id", body.id}, {"source_entity_ids", body.sources}, {"layer_id", body.layer}, {"role", body.role},
        {"vertices", std::move(vertices)}, {"triangles", std::move(faces)}};
}

void write_json(const fs::path& path, const Json& value)
{
    std::ofstream file(path, std::ios::binary);
    require(file.good(), "CAD 출력 파일을 열 수 없습니다.");
    file << value.dump();
    file.close();
    require(file.good(), "CAD 출력 파일을 닫을 수 없습니다.");
}

Json read_input(const fs::path& source, const fs::path& output)
{
    require(fs::file_size(source) <= 2 * 1024 * 1024, "작업자 요청이 2 MiB를 초과했습니다.");
    require(fs::is_directory(output) && fs::is_empty(output), "빈 CAD 작업 출력 폴더가 필요합니다.");
    std::ifstream file(source, std::ios::binary);
    require(file.good(), "CAD 요청을 열 수 없습니다.");
    const auto input = Json::parse(file);
    const auto& snapshot = input.at("snapshot");
    require(snapshot.at("project_id") == input.at("project_id")
        && snapshot.at("revision_id") == input.at("revision_id")
        && snapshot.at("content_hash") == input.at("source_hash"), "CAD 요청의 스냅샷 참조가 다릅니다.");
    identity(input.at("run_id"));
    return input;
}

int execute(const fs::path& source, const fs::path& output)
{
    const auto input = read_input(source, output);
    const auto& run = input.at("run_id");
    const auto& snapshot = input.at("snapshot");
    std::vector<ViaContact> connections;
    const auto bodies = build(input, source.parent_path(), connections);
    const auto step = output / "model.step";
    const auto parts = input.value("environment_parts", Json::array());
    if (!parts.empty())
    {
        std::map<std::string, TopoDS_Shape> original;
        for (const auto& body : bodies)
        {
            original.emplace(body.id, body.shape);
        }
        environment_review(parts, original);
    }
    export_step(bodies, step);
    const auto verified = read_step(bodies, connections, parts, step);
    TopoDS_Compound compound;
    TopoDS_Builder topology;
    topology.MakeCompound(compound);
    Json mesh = Json::array();
    std::size_t triangles = 0;
    for (const auto& body : bodies)
    {
        topology.Add(compound, body.shape);
        mesh.push_back(mesh_body(body, triangles));
    }
    std::ofstream brep(output / "model.brep", std::ios::binary);
    BRepTools::Write(compound, brep);
    brep.close();
    require(brep.good(), "OCCT B-rep 저장이 실패했습니다.");
    write_json(output / "mesh.json", {{"schema", "rfad.display-mesh/0.1"}, {"snapshot", snapshot},
        {"run_id", run}, {"unit", "mm"}, {"purpose", "display_only"}, {"linear_deflection_mm", LinearDeflection},
        {"angular_deflection_rad", AngularDeflection}, {"bodies", std::move(mesh)}});
    Json validation{{"status", "passed_same_kernel"}, {"kernel_independent", false},
        {"occt", OCC_VERSION_COMPLETE}, {"run_id", run}, {"linear_tolerance_mm", Tolerance},
        {"body_count", bodies.size()}, {"triangle_count", triangles}, {"bodies", verified.at("bodies")},
        {"via_contacts", verified.at("via_contacts")}};
    if (verified.contains("environment_placement"))
    {
        validation["environment_placement"] = verified.at("environment_placement");
    }
    if (verified.contains("environment_sources"))
    {
        validation["environment_sources"] = verified.at("environment_sources");
    }
    write_json(output / "validation.json", validation);
    return 0;
}

/**
 * @brief 별도 프로세스에서 기존 STEP과 B-rep를 읽고 검수 보고서만 기록한다.
 */
int verify_step(const fs::path& source, const fs::path& output)
{
    const auto input = read_input(source, output);
    std::vector<ViaContact> connections;
    const auto bodies = build(input, source.parent_path(), connections);
    auto verified = read_step(bodies, connections, input.value("environment_parts", Json::array()), source.parent_path() / "model.step", true);
    std::ifstream stream(source.parent_path() / "model.brep", std::ios::binary);
    require(stream.good(), "재수신할 B-rep 파일을 열 수 없습니다.");
    BRep_Builder brep_builder;
    TopoDS_Shape restored;
    BRepTools::Read(restored, stream, brep_builder);
    require(!restored.IsNull() && BRepCheck_Analyzer(restored).IsValid(), "봉인한 B-rep 위상이 유효하지 않습니다.");
    TopoDS_Compound reference;
    TopoDS_Builder topology;
    topology.MakeCompound(reference);
    for (const auto& body : bodies)
    {
        topology.Add(reference, body.shape);
    }
    const auto measured = measure(restored);
    const auto [error, deviation] = compare_measure(measure(reference), measured);
    verified["brep"] = {{"solid_count", measured.solids}, {"volume_mm3", measured.volume},
        {"max_bounds_error_mm", error}, {"volume_error_mm3", deviation}};
    verified["status"] = "passed_same_kernel";
    verified["kernel_independent"] = false;
    verified["reader"] = "OCCT STEPCAFControl_Reader";
    verified["linear_tolerance_mm"] = Tolerance;
    write_json(output / "verified.json", {{"run_id", input.at("run_id")}, {"snapshot", input.at("snapshot")},
        {"worker_occt", OCC_VERSION_COMPLETE}, {"verification", verified}});
    return 0;
}

template<typename Char>
int run(int argc, Char* argv[])
{
    try
    {
        Message::DefaultMessenger()->ChangePrinters().Clear();
        if (argc == 2 && fs::path(argv[1]) == "--probe")
        {
            BRepPrimAPI_MakeBox builder(1., 1., 1.);
            const auto& box = builder.Shape();
            require(!box.IsNull() && BRepCheck_Analyzer(box).IsValid(), "OCCT 연결 검사 형상이 유효하지 않습니다.");
            std::cout << Json({{"probe", "tracewave.cad.probe/1"}, {"occt", OCC_VERSION_COMPLETE}}).dump() << '\n';
            return 0;
        }
        if (argc == 4 && fs::path(argv[1]) == "assemble")
        {
            assemble_step(fs::path(argv[2]), fs::path(argv[3]));
            return 0;
        }
        if (argc == 4 && fs::path(argv[1]) == "verify")
        {
            return verify_step(fs::path(argv[2]), fs::path(argv[3]));
        }
        if (argc == 4 && fs::path(argv[1]) == "inspect-step")
        {
            inspect_step(fs::path(argv[2]), fs::path(argv[3]));
            return 0;
        }
        require(argc == 3, "사용법 tracewave-cad-worker --probe 또는 [assemble|verify|inspect-step] <입력> <출력>");
        return execute(fs::path(argv[1]), fs::path(argv[2]));
    }
    catch (const ContactError& error)
    {
        std::cerr << "E_CONNECTIVITY " << error.what() << '\n';
    }
    catch (const StoredStepError& error)
    {
        std::cerr << error.code << ' ' << error.what() << '\n';
    }
    catch (const Standard_Failure& error)
    {
        std::cerr << "E_GEOMETRY " << error.GetMessageString() << '\n';
    }
    catch (const std::exception& error)
    {
        std::cerr << "E_GEOMETRY " << error.what() << '\n';
    }
    return 2;
}
}

#ifdef _WIN32
int wmain(int argc, wchar_t* argv[])
#else
int main(int argc, char* argv[])
#endif
{
    return run(argc, argv);
}
